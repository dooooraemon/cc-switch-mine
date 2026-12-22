# 技术设计方案 02：Antigravity 配置保真与 Responses 代理转换

> **修订记录（R4，响应步骤 5 复核与验证整改）**：针对代码规范审查、需求与方案核对及执行效果验证发现的 7 项必须整改问题与 1 项验证缺口修订方案：① `mergeAgyModelsFromLiveConfig` 保留非正数/非数字 `maxTokens`/`maxOutputTokens` 原值以防绕过 `limitInvalid` 校验，语义未变化时返回原 `gateway` 引用，并在 `ProviderForm.tsx` 通过备份 `Map` 防止编辑器逐键暂改短 `modelId` 时永久丢失 `effortVariants`/`defaultEffort`/`supportsImages`；② `handlers.rs` 非流式 Responses 转换在 move `parsed` 前检查 `terminal_value_response_succeeded(&parsed)` 再触发 `terminal_hook`；③ `transform_agy_responses.rs` 抽取 `allocate_tool_index` 修复空 `item_id` 索引碰撞，并按单条 `reasoning` item 回退读取 `content`；④ `agy_config.rs` 往返单测改为内联脱敏 fixture（去除未跟踪 `docs/reference/` 依赖与设备主机名，并补齐 `gateway.enabled`/`apiKey` 断言）；⑤ 对 `AgyGatewayFields.tsx` 执行 Prettier 格式化；⑥ 补充 `ProviderForm` + `AgyConfigEditor` + `useAgyLiveConfig` 组件级 300ms 重投影保真测试；⑦ 移除清单中仓库不存在的 `src/i18n/locales/en.json`。
>
> **修订记录（R3，响应第 2 轮复审意见）**：修正非流式 `body_timeout` 字段来源为 `ctx.app_config.non_streaming_timeout` 并补齐非流式 `terminal_hook` 调用与 `status`/响应头处理；放宽 `ProviderForm.tsx` 空表单隐藏 `AgyConfigEditor` 条件；在 `useAgyLiveConfig.ts` 增加 `markProjectedDraft`（跳过本次 `draftKey` 回写）彻底消除 `onChange` 同步回环覆盖竞态；明确 `mergeAgyModelsFromLiveConfig` 采用替换语义（删键即时生效）并在 `ProviderForm.tsx` 前置 `agyGatewayIssue` 校验前执行合并；补齐 `resolve_responses_url` 双方 query 合并与 `build_probe_url` 前置校验保留规则。
>
> **修订记录（R2，响应第 1 轮审核意见）**：修正 `handle_agy` 中 `result.provider` borrow-after-move 编译缺陷；明确 `agyLiveConfig` 合并策略；对齐 `resolve_responses_url` 与 `model_probe::build_probe_url` 规则；补全 SSE/非流式接线契约；明确 `supportsThinking: false` 语义；补齐必改测试清单与旧契约注释。

## 1. 方案基线与需求引用

- 日期：2026-12-22
- 仓库基线：`main`（当前最新提交 `e62046ed8`）
- 需求引用：[01_详细需求.md](../01_详细需求.md)（需求 2、需求 3）
- 与方案 01 关系：改动文件集合完全正交，无前置依赖，可并行实施。

## 2. 已确认的决定

| 事项 | 边界与结论 |
|---|---|
| 直连模型名称 | 直连模式下**不再**将 `DIRECT_EFFORT_MODELS` 展开为带 `-low/-medium/-high/-xhigh` 后缀的条目，始终输出裸 `modelId` 与裸 `defaultModelId` |
| 直连模型扩展字段 | 完整保留 `models.list[]` 的 `provider`、`supportsThinking`、`thinkingBudget`、`supportsThoughtCirculation` 等扩展字段（保存、读回、投影与代理变体均不丢） |
| `supportsThinking: false` 语义 | 与既有 `agy_config.rs` 和 `live/project/agy.rs` 语义保持一致：`supportsThinking: true` 保留，`supportsThinking: false` / `null` 视为未开启不写入 JSON（避免无意义噪声） |
| 直连 `gateway.url` | OpenAI 协议下直连保留用户填写的路径（含末尾 `/v1`，仅去首尾空白与末尾 `/`）；`genai` 协议保持现有去 `/v1beta` 行为 |
| 代理模式上游转换 | 为 Antigravity 代理模式新增上游 OpenAI Responses 协议双向转换（Chat Completions ↔ Responses），由可选字段 `gateway.upstreamApiFormat`（`"passthrough"` / `"openai_responses"`）控制，默认透传 |
| 工具兼容与探测 | 普通 Chat 透传与 Responses 转换均对 Gemini 模型清洗非字符串 enum；`model_probe` 对 Antigravity 卡片按实际协议与上游格式构造探测目标，且与代理层共用同一 URL 解析规则 |

## 3. 背景、目标与非目标

- **背景**：
  1. `live/project/agy.rs` 在直连投影时将 `gemini-4-{argon,carbon,hydrogen,neon}` 强制展开为带 `-low/-medium/-high/-xhigh` 后缀的条目；同时 `model_entry()` 仅白名单保留 5 个字段，`read_gateway_settings()` 也只读回这 5 个字段，`AgyProjection::of()` 对 OpenAI 协议也强行调用 `gateway_url()` 剥离 `/v1`，导致保存后无法保真维持 `docs/reference/gemini-code-1797924192401.json`。
  2. 用户切换到代理模式期望自由切换思考档位，但实测中转站 `https://ag.fbox360.com/v1/chat/completions` 仅开通 `gemini-4-neon`、`deepseek-flash`、`deepseek-v4-pro`、`gpt-6.2-sol`，对其余 Gemini 4 模型与 `gpt-6.3-astra` 均报 400 `模型名错误`；而 `https://ag.fbox360.com/v1/codex/responses` 全量支持这些模型并原生支持 `reasoning.effort`。此前填 `https://ag.fbox360.com/v1/codex` 会因仅支持 Chat 透传被拼成 `/v1/codex/v1/chat/completions` 报 404。
- **目标**：实现直连配置双向无损保真（无强制后缀、不丢扩展字段、OpenAI 直连保留 `/v1`），并新增 Antigravity 代理模式下 OpenAI Chat Completions ↔ OpenAI Responses 的完整流式/非流式转换链路，修复 `model_probe` 的 Agy 目标提取。
- **非目标**：不新增 Anthropic Messages 转换；不改写其他应用的协议转换；不修改 `tests/config/agyGemini4Models.json` 的深链预览数据（`gemini_4_model_options` 本身保留不变）。

## 4. 现状与关键约束（基于源码证据）

- `src-tauri/src/live/project/agy.rs`：
  - `models_block(options, route)` 在 `route == false` 时调用 `direct_effort_levels(id, openai)` 展开 `-<level>` 条目，导致直连出现后缀。
  - `model_entry(id, options, images)` 仅提取 `displayName`、`maxTokens`、`maxOutputTokens`、`supportsThinking`、`supportsImages`，丢弃 `provider`、`thinkingBudget`、`supportsThoughtCirculation` 等字段；仅在 `supportsThinking == true` 时写入该键。
  - `AgyProjection::of()` 无条件调用 `gateway_url()` 去掉 `/v1beta` 与 `/v1`。
- `src-tauri/src/agy_config.rs::read_gateway_settings()`：读回 `models.list[]` 时仅拷贝白名单字段，丢弃扩展字段；仅在 `supportsThinking == true` 时读回。
- `src-tauri/src/services/provider/agy_direct.rs`：`validate_gateway_options()` 未允许 `upstreamApiFormat`；`validate_model_options()` 未显式校验 `provider`、`thinkingBudget`、`supportsThoughtCirculation`。
- `src/components/providers/forms/AgyGatewayFields.tsx`、`ProviderForm.tsx`、`hooks/useAgyLiveConfig.ts`：
  - 表单没有 `upstreamApiFormat` 选择项；
  - `useAgyLiveConfig` 在任意表单草稿变更 300ms 后调用 `getEditorView("agy", draftRow, category)` 并通过 `spliceAgyOwnedKeys()` 整体覆盖底部文本框的 `models` 键；若不把底部编辑的扩展字段同步回 `agyGateway`，改任意表单项就会在 300ms 后覆盖丢失扩展字段。
- `src-tauri/src/proxy/providers/agy.rs`、`forwarder.rs`、`handlers.rs`、`response_processor.rs`：
  - `handle_agy` 透传 `/agy/v1/chat/completions`，`AgyAdapter::extract_base_url` 先经 `gateway_url()` 剥离 `/v1` 再拼 `/v1/chat/completions`。
  - `handle_agy` 中 `ctx.provider = result.provider;` 会 move 走 `result.provider`，后续需使用 `&ctx.provider`。
  - `forwarder.rs` 中 `upstream_stream_mode::is_conversation_endpoint` 对 `AppType::Agy` 返回 `false`；`is_streaming_request` 与 `outbound_model` 在 `forwarder.rs:2350-2370` 从转换后的 `filtered_body` 刷新。
  - `response_processor.rs` 提供 `is_sse_response(&response, is_stream)`、`read_decoded_body`、`strip_entity_headers_for_rebuilt_body`、`create_logged_passthrough_stream_with_terminal_hook`（要求流元素为 `Result<Bytes, std::io::Error> + Send + 'static`）。
- `src-tauri/src/services/model_probe.rs::build_probe_url`：对 `OpenAiResponses` 的规则是：以 `/responses` 结尾不变；以 `/v1` 结尾追加 `/responses`；纯 origin 追加 `/v1/responses`；其余非空路径（如 `/v1/codex`、`/api`）一律追加 `/responses`。
- `src-tauri/src/commands/model_probe.rs::extract_provider_probe_target`：`AppType::Agy` 分支硬编码 `GeminiAdapter` 与 `"gemini_native"`，忽略卡片的 `wireProtocol` 与 `upstreamApiFormat`。
- 可复用既有设施：`crate::proxy::providers::transform_codex_chat_gemini_schema::adapt_chat_tools_for_gemini`、`crate::proxy::providers::transform_responses::RESPONSES_MIN_MAX_OUTPUT_TOKENS`、`crate::proxy::sse::{strip_sse_field, SseBuffer}`、`crate::proxy::handlers::process_response`（用于非 2xx 错误透传与日志记录）。

## 5. 设计决策与冲突说明

### 5.1 冲突说明

> 冲突说明：与既有文档 `docs/agy-route-stack-design-zh.md` 存在冲突（原约定为直连对实测过的 `gemini-4-{argon,carbon,hydrogen,neon}` 发布 `<模型>-<档位>` 后缀，且代理层不做协议格式转换、OpenAI 统一剥离末尾 `/v1`）。本次调整原因是用户中转站只支持裸模型名且 `/v1/chat/completions` 仅开通部分模型，而 `/v1/codex/responses` 全量支持 Gemini 4 全系与 `gpt-6.3-astra` 且原生支持 `reasoning.effort`；用户已明确拍板取消直连后缀、保留 `/v1` 与模型扩展字段，并为 Antigravity 代理模式新增 OpenAI Responses 协议转换。

### 5.2 直连配置保真

1. **`live/project/agy.rs`**：
   - `models_block(options, route)`：当 `!route`（直连）时，直接 `list.push(entry)`，始终保持裸 `modelId` 与裸 `defaultModelId`（不再调用 `direct_effort_levels`）；`route == true`（代理/聚合）时仍按 `effortVariants` 展开 `<id>@effort-<level>` 变体（确保代理模式仍可在菜单切换思考档位）。`direct_effort_levels` 若仍被 `gemini_4_model_options` 引用则保留其函数（并保持 `tests/config/agyGemini4Models.json` 通过）。
   - `model_entry(id, options, images)`：在写入标准校验字段（`displayName`、`maxTokens`、`maxOutputTokens`、`supportsThinking`（仅 `true` 时写入）、`supportsImages`）后，遍历 `options` 对象，将除控制/标准键（`displayName`、`maxTokens`、`maxOutputTokens`、`supportsThinking`、`supportsImages`、`effortVariants`、`defaultEffort`、`modelId`）之外的所有键值原样拷贝到条目中，使 `provider`、`thinkingBudget`、`supportsThoughtCirculation` 等扩展字段在直连与代理变体（`variant_entry` 基于 `entry` 克隆）均完整保留。
   - `AgyProjection::of()`：
     - `protocol == WIRE_OPENAI` 时，`url` 仅做 `raw.trim().trim_end_matches('/')`（保留 `/v1` 等用户路径）；
     - `protocol == WIRE_GENAI` 时，维持 `gateway_url(raw)`（去掉末尾 `/v1beta` / `/v1`）。
     - 保留公开函数 `gateway_url()` 供 `AgyAdapter`（透传 `openai_chat` 及 `genai`）使用，确保代理转发 `/v1/chat/completions` 不拼成 `/v1/v1/chat/completions`。
   - 新增常量 `pub const UPSTREAM_API_FORMAT_PASSTHROUGH: &str = "passthrough";`、`pub const UPSTREAM_API_FORMAT_RESPONSES: &str = "openai_responses";` 与 `pub fn row_upstream_api_format(settings: &Value) -> &'static str`（缺失或非 `"openai_responses"` 返回 `"passthrough"`）。
   - 更新文件头部/字段旧契约注释（`agy.rs:94-100` 等关于直连 Gemini 4 写后缀的描述）。
2. **`agy_config.rs::read_gateway_settings()`**：
   - 读回 `models.list[]` 时，标准字段（`displayName`、`maxTokens`、`maxOutputTokens`、`supportsThinking`（仅 `true`）、`supportsImages`（仅 `true`））保持原有校验；其余非 `modelId` 键（`provider`、`thinkingBudget`、`supportsThoughtCirculation` 及其他未知字段）原样写入 `modelOptions[id]`。
3. **`services/provider/agy_direct.rs`**：
   - `validate_gateway_options()`：允许 `upstreamApiFormat` 为 `null` / `""` / `"passthrough"` / `"openai_responses"`，其他值返回 `agy.gateway.invalid`。
   - `validate_model_options()`：补充校验——`provider`（若存在且非 null）必须为无控制字符字符串；`thinkingBudget`（若存在且非 null）必须为整数（允许 `-1` 动态思考与 `>= 0`）；`supportsThoughtCirculation`（若存在且非 null）必须为布尔值。其他未知扩展字段放行不拦。
4. **前端保真与单源合并（消除 `useAgyLiveConfig` 竞态）**：
   - `AgyGatewayFields.tsx`：
     - `AgyGatewayDraft` 新增必填字段 `upstreamApiFormat: AgyUpstreamApiFormat`（`"passthrough" | "openai_responses"`，默认 `"passthrough"`）。
     - `agyGatewayFromSettings()` 读回 `upstreamApiFormat`（不在 `rest` 中重复保存）；`agyGatewayToSettings()` 仅在 `"openai_responses"` 时写入 `gateway.upstreamApiFormat`。
     - 当 `wireProtocol === "openai"` 时渲染「上游接口格式」下拉框（`OpenAI Chat Completions` 透传 / `OpenAI Responses API` 转换），选 `openai_responses` 时在下方展示简短提示（仅代理/路由模式生效，直连时按 OpenAI Chat 协议直连）。
     - 更新 `AgyGatewayFields.tsx:72-76` 中关于直连 Gemini 4 写后缀的旧注释。
   - **纯函数 `mergeAgyModelsFromLiveConfig(gateway: AgyGatewayDraft, liveConfigText: string, preservedRows?: ReadonlyMap<string, AgyModelRow>): AgyGatewayDraft`**（导出自 `AgyGatewayFields.tsx`）：
     - 若 `liveConfigText` 无法解析为 JSON 对象或不包含 `models.list` 数组，则原样返回 `gateway`。
     - 若包含 `models.list[]` 数组：以 `models.list[]` 的顺序和裸 `modelId` 为准构建模型列表（并将 `models.defaultModelId` 排在首位，若其存在于列表中），从而支持空表单直接粘贴参考 JSON。
     - **非法上限原样保留（R4）**：对 `maxTokens` / `maxOutputTokens`，只要 JSON 条目中存在该键且非 `null` / `undefined`（包括 `0`、负数、小数、非数字字符串），一律保留为字符串（如 `String(value)`），禁止静默转为 `undefined`，确保既有 `agyModelRowIssue` 返回 `limitInvalid` 拦截。
     - **代理字段匹配与备份恢复（R4）**：对每个条目，优先从 `gateway.models` 按 `id` 匹配，未命中时再从可选 `preservedRows` 备份 `Map` 按 `id` 匹配，保留纯代理控制字段（`rowId`、`effortVariants`、`defaultEffort`、`supportsImages`）；对 `row.extra` 采用**整体替换**（而非浅合并）：仅写入该 JSON 条目中除托管键（`modelId`、`displayName`、`maxTokens`、`maxOutputTokens`、`supportsImages`、`effortVariants`、`defaultEffort`）之外的键，且 `supportsThinking: false` / `null` 忽略（只保留 `true`）。
     - **无变化返回原引用（R4）**：若新构建的 `models` 语义内容（每行 `id` 与托管/扩展字段）与原 `gateway.models` 完全一致，直接返回原 `gateway` 引用，避免编辑无关键（如 `userSettings` / `plugins`）时用旧 `models.list` 覆写上方尚未投影成功的编辑。
   - **消除 `useAgyLiveConfig` 300ms 回写竞态与空表单隐藏编辑器问题**：
     - **`src/components/providers/forms/hooks/useAgyLiveConfig.ts`**：新增方法 `markProjectedDraft(draftRow)`（更新 `lastProjected.current` 为新的 `JSON.stringify(nextDraftRow)`）。当底部 JSON 编辑器触发合法 JSON `onChange` 时，`ProviderForm.tsx` 通过 `buildAgyDraftRow` 共享纯函数计算一致键序对象并跳过本次自触发重投影；用户后续再改表单控件时重投影仍完整保留扩展字段。
     - **`src/components/providers/forms/ProviderForm.tsx`**：
       - 维护 `agyModelMetaBackupRef`（`Map<string, AgyModelRow>`），每次上方表单增删/更新模型行或打开编辑时更新；底部 JSON 编辑器 `onChange` 调用 `mergeAgyModelsFromLiveConfig(agyGateway, nextText, agyModelMetaBackupRef.current)`，即使逐键把 `"gemini-4-neon"` 暂改短为 `"gemini-4-neo"` 再补回 `"gemini-4-neon"`，`effortVariants`/`defaultEffort`/`supportsImages` 也不会丢失。
       - 放宽编辑器渲染条件：在 `appId === "agy"` 且 `category !== "official"` 时始终渲染 `AgyConfigEditor`。
       - 在 `agyGatewayIssue` 与最终提交载荷构造之前统一基于 `effectiveAgyGateway = mergeAgyModelsFromLiveConfig(agyGateway, agyLiveConfig, agyModelMetaBackupRef.current)` 执行校验与保存。
       - 仅同步更新仓库实际存在的 `src/i18n/locales/zh.json`（仓库不存在 `src/i18n/locales/en.json`）。

### 5.3 Antigravity 代理模式 Chat Completions ↔ OpenAI Responses 转换

1. **新增 `src-tauri/src/proxy/providers/transform_agy_responses.rs`**（在 `src-tauri/src/proxy/providers/mod.rs` 导出）：
   - `pub fn chat_completions_to_responses(body: Value) -> Result<Value, ProxyError>`：
     - 复制 `model`、`stream`；若未显式设置 `store`，设 `store: false`。
     - `messages` 转换：
       - `system` / `developer` 消息提取文本并用 `\n\n` 合并为 `instructions`（若内容为多段 text 数组则拼接其中 `text` 字段）。
       - `user` 消息：字符串转 `[{ type: "input_text", text }]`；数组逐段转 `text` → `input_text`、`image_url`（字符串或 `{ url, detail }`）→ `input_image`（保留 `detail` 若存在）；`content: null` 跳过或空数组。
       - `assistant` 消息：非空文本（字符串或数组 text 段）转 `{ type: "message", role: "assistant", content: [{ type: "output_text", text }] }`；`tool_calls[]` 每项 `function` 转独立顶层 `{ type: "function_call", call_id: id, name, arguments }`（`arguments` 若非字符串则 JSON 序列化）。
       - `tool` 消息转 `{ type: "function_call_output", call_id: tool_call_id, output }`（字符串原样，数组/对象用 `serde_json::to_string` 序列化，缺省为 `""`）。
     - `tools` 转换：先对 Chat 格式调用 `transform_codex_chat_gemini_schema::adapt_chat_tools_for_gemini(&mut body)` 清洗 Gemini 非字符串 enum；再将 `{ type: "function", function: { name, description, parameters, strict } }` 扁平化为 `{ type: "function", name, description, parameters, strict }`。
     - `tool_choice`：字符串 `"auto"` / `"none"` / `"required"` 原样保留；`{ type: "function", function: { name } }` 转为 `{ type: "function", name }`。
     - 参数映射：`parallel_tool_calls`、`temperature`、`top_p` 原样透传；`max_completion_tokens` 优先于 `max_tokens`，映射为 `max_output_tokens` 且下限钳制 `RESPONSES_MIN_MAX_OUTPUT_TOKENS`（16）。
     - 思考参数：`reasoning_effort` 非空字符串时映射为 `reasoning: { "effort": level }`（`"low"|"medium"|"high"|"xhigh"|"max"|"none"` 均**原样透传**，不强加 `summary`；上游中转站自行决定或返回 400）；若无 `reasoning_effort` 且客户端已传 `reasoning` 对象则保留。
     - 移除 Chat 专属字段：`messages`、`stream_options`、`max_tokens`、`max_completion_tokens`、`reasoning_effort`。
   - `pub fn responses_to_chat_completions(body: Value) -> Result<Value, ProxyError>`：
     - 从 `output[]` 收集：`message` 中 `output_text` / `refusal` 文本拼接为 `content`（无文本且有 `tool_calls` 时置 `null`）；`reasoning` 项按**单条 item** 判断（R4）：先记录 `let before = reasoning_parts.len();`，收集该 item 的 `summary[].text`，仅当 `reasoning_parts.len() == before` 时回退读取该 item 的 `content[].text`，避免前项有 `summary` 时跳过后项 `content`；`function_call` 转为 `tool_calls[]`（`id: call_id || id`、`type: "function"`、`function: { name, arguments }`）。
     - `finish_reason`：有 `tool_calls` → `"tool_calls"`；`status == "incomplete"` 且 `incomplete_details.reason == "max_output_tokens"` → `"length"`；`content_filter` → `"content_filter"`；其余 `"stop"`。
     - `usage`：`input_tokens` → `prompt_tokens`，`output_tokens` → `completion_tokens`，`total_tokens`（或两者之和），`input_tokens_details.cached_tokens` → `prompt_tokens_details.cached_tokens`，`output_tokens_details.reasoning_tokens` → `completion_tokens_details.reasoning_tokens`。
     - 输出标准 `chat.completion` JSON。
   - `pub fn create_chat_sse_stream_from_responses<S, E>(stream: S) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static`（其中 `S: Stream<Item = Result<Bytes, E>> + Send + 'static, E: Into<std::io::Error>`，或内部将错误统一映射为 `std::io::Error`）：
     - 使用 `SseBuffer` 解析 SSE 帧，复用 `strip_sse_field`；**事件类型优先取 SSE `event:` 行，缺失时回落 `payload.get("type").and_then(Value::as_str)`**。
     - 状态：`id`、`model`、`created`、`sent_role`、`tool_call_index_by_item_id`、`next_tool_index`、`tool_args_emitted`、`saw_tool_call`、`finished`。
     - 事件映射：
       - `response.created`：记录 `id`/`model`/`created`，发首包 `delta: { role: "assistant", content: "" }`（仅一次）。
       - `response.output_text.delta`：若未发 `role` 先补发首包；发 `delta: { content: delta }`。
       - `response.reasoning_summary_text.delta` / `response.reasoning_text.delta`：发 `delta: { reasoning_content: delta }`。
       - `response.output_item.added` / `response.function_call_arguments.delta` / `response.output_item.done`（`item.type == "function_call"`）：统一抽取 `allocate_tool_index(&mut self, item_id: &str) -> usize`（R4）：仅当 `!item_id.is_empty()` 时在 `tool_call_index_by_item_id` 中复用/写入映射，空 `item_id` 每次分配新递增索引，防止多个缺 `id`/`call_id` 的并发工具调用碰撞到 index 0。
       - `response.output_item.added`：置 `saw_tool_call = true`，发 `delta: { tool_calls: [{ index, id: call_id, type: "function", function: { name, arguments: "" } }] }`。
       - `response.function_call_arguments.delta`：标记 `tool_args_emitted`，发 `delta: { tool_calls: [{ index, function: { arguments: delta } }] }`。
       - `response.output_item.done`：若未发过 `arguments.delta` 且 `item.arguments` 非空，补发完整 `arguments` 兜底（若未见过 `added` 则同时补齐 `id`/`type`/`name`）。
       - `response.completed` / `response.incomplete`：发带 `finish_reason` 与 `usage` 的终态 chunk（`delta: {}`），再发 `data: [DONE]\n\n` 并置 `finished = true`。
       - `response.failed` / `error`：发 `data: {"error": ...}\n\n` 再发 `data: [DONE]\n\n` 并置 `finished = true`。
       - 流 EOF 且未 `finished`：若已启动输出则补发 `finish_reason` 与 `data: [DONE]\n\n`。
2. **`src-tauri/src/proxy/providers/agy.rs`**：
   - 更新文件头部注释（说明现支持可选 `openai_responses` 上游转换）。
   - 新增 `pub fn should_convert_chat_to_responses(provider: &Provider, endpoint: &str) -> bool`：`row_wire_protocol == WIRE_OPENAI`、`row_upstream_api_format == UPSTREAM_API_FORMAT_RESPONSES` 且去掉 query 后的路径为 `"/v1/chat/completions"`。
   - 新增 `pub fn resolve_responses_url(raw_base_url: &str, query: Option<&str>) -> String`（**与 `services/model_probe.rs::build_probe_url` 的 `OpenAiResponses` 分支严格对齐**）：
     - 先分离 `raw_base_url` 自带的 `?query`（若有，去掉前导 `?`）；若入参 `query` 也非空（同样去掉前导 `?`），两者用 `&` 合并；
     - `base = path.trim().trim_end_matches('/')`；
     - 若 `base.ends_with("/responses")`：不追加路径；
     - 若 `base.ends_with("/v1")`：追加 `/responses`；
     - 若为纯 origin（无路径，如 `https://relay.example`）：追加 `/v1/responses`；
     - 其余非空路径（如 `https://ag.fbox360.com/v1/codex`、`https://relay.example/api`）：一律追加 `/responses`。
     - 末尾按需拼回合并后的 `?query`。
     - `model_probe.rs::build_probe_url` 保留空值、scheme 校验与 `is_full_url` 短路，仅在 `ProbeProtocol::OpenAiResponses` 分支调用 `resolve_responses_url(raw, None)`，确保探测与代理永不分叉。
3. **`src-tauri/src/proxy/forwarder.rs`**：
   - 计算 `let agy_chat_to_responses = matches!(app_type, AppType::Agy) && super::providers::agy::should_convert_chat_to_responses(provider, endpoint);`。
   - **URL 选择链**（位于 `forwarder.rs:1958` 之前，优先级高于 `is_full_url` 与 `adapter.build_url`）：
     - 若 `agy_chat_to_responses`：直接从 `provider.settings_config.pointer("/env/GOOGLE_GEMINI_BASE_URL").and_then(Value::as_str)` 读取原始值（缺失或空白返回 `ProxyError::ConfigError`），调用 `resolve_responses_url(raw, passthrough_query.as_deref())`。
   - **请求体转换**：
     - `agy_chat_to_responses` 为真时，调用 `transform_agy_responses::chat_completions_to_responses(mapped_body)?`（内部先对 Gemini 模型清洗非字符串 enum）。
     - `matches!(app_type, AppType::Agy)` 且非 `agy_chat_to_responses` 的普通透传分支，若路径为 `/v1/chat/completions` 且模型为 Gemini，调用 `adapt_chat_tools_for_gemini(&mut request_body)`。
   - `force_identity_encoding` 纳入 `agy_chat_to_responses`。
4. **`src-tauri/src/proxy/handlers.rs`**：
   - 在 `handle_agy` 中，**在 `ctx.provider = result.provider;` 之后**使用 `&ctx.provider` 判断（避免 borrow-after-move）：
     ```rust
     if crate::proxy::providers::agy::should_convert_chat_to_responses(&ctx.provider, path) {
         return handle_agy_responses_to_chat_transform(
             response, &ctx, &state, is_stream, connection_guard,
         ).await;
     }
     ```
   - `handle_agy_responses_to_chat_transform` 契约：
     - **非 2xx**：直接复用 `process_response(response, ctx, state, &OPENAI_PARSER_CONFIG, false, connection_guard).await`（与 `handlers.rs:1695` 一致，保留原状态码、错误体与失败日志）。
     - 调用 `let (response, terminal_hook) = response.take_success_terminal_hook();`。
     - **流式**（`is_sse_response(&response, is_stream)` 且非 `response.is_json()`，避免上游忽略 `stream: true` 返回 JSON 时误走 SSE）：将 `response.bytes_stream()` 的错误映射为 `std::io::Error::other`，送入 `create_chat_sse_stream_from_responses`，再经 `create_logged_passthrough_stream_with_terminal_hook(sse_stream, ctx.tag, None, ctx.streaming_timeout_config(), connection_guard, terminal_hook)` 输出 `Content-Type: text/event-stream` + `Cache-Control: no-cache`。（说明：Antigravity OpenAI 协议成功请求按既定设计由会话日志导入计费，故 `usage_collector` 传 `None`。）
     - **非流式**：
       ```rust
       let _connection_guard = connection_guard;
       let body_timeout = if ctx.app_config.auto_failover_enabled
           && ctx.app_config.non_streaming_timeout > 0
       {
           std::time::Duration::from_secs(ctx.app_config.non_streaming_timeout as u64)
       } else {
           std::time::Duration::ZERO
       };
       let (mut response_headers, status, bytes) =
           read_decoded_body(response, ctx.tag, body_timeout).await?;
       let parsed: Value = serde_json::from_slice(&bytes)
           .map_err(|e| ProxyError::TransformError(format!("Failed to parse Responses body: {e}")))?;
       let successful_terminal = terminal_value_response_succeeded(&parsed);
       let chat_body = transform_agy_responses::responses_to_chat_completions(parsed)?;
       let response_bytes = serde_json::to_vec(&chat_body)
           .map_err(|e| ProxyError::TransformError(format!("Failed to serialize Chat body: {e}")))?;
       if successful_terminal {
           if let Some(hook) = terminal_hook.take() {
               hook().await;
           }
       }
       strip_entity_headers_for_rebuilt_body(&mut response_headers);
       strip_hop_by_hop_response_headers(&mut response_headers);
       response_headers.remove(axum::http::header::CONTENT_TYPE);
       // 保留 `status` 构造 Response，设置 Content-Type: application/json
       ```
       （注：先检查 `terminal_value_response_succeeded(&parsed)` 再 move `parsed`，确保 HTTP 200 下含 `error` 或 `status: "failed"` 的响应不会误触发成功 `terminal_hook`，与 `handlers.rs:2099-2125` 严格一致。）
5. **`src-tauri/src/commands/model_probe.rs`**：
   - 修复 `extract_provider_probe_target` 的 `AppType::Agy` 分支：
     - 读取原始 `GOOGLE_GEMINI_BASE_URL`（仅 `genai` 缺失时回落 `DEFAULT_GEMINI_BASE_URL`）与 `GEMINI_API_KEY`；
     - `row_wire_protocol == WIRE_OPENAI` 且 `row_upstream_api_format == UPSTREAM_API_FORMAT_RESPONSES` → `api_format: "openai_responses"`；
     - `row_wire_protocol == WIRE_OPENAI` 且非 `openai_responses` → `api_format: "openai_chat"`；
     - 其余 → `api_format: "gemini_native"`。

## 6. 预计改动文件与符号清单

| 文件路径 | 改动职责与符号 | 不可破坏的既有行为 |
|---|---|---|
| `src-tauri/src/live/project/agy.rs` | `models_block` 直连取消后缀展开；`model_entry` 保留扩展字段；`AgyProjection::of` 对 OpenAI 保留 `/v1`；新增 `UPSTREAM_API_FORMAT_*` 与 `row_upstream_api_format`；更新 `gemini_4_publishes_suffixed_levels_when_direct` 与旧注释 | `genai` 协议与 `gateway_url()`、代理变体 `@effort-<level>`、`gemini_4_model_options` 及 `tests/config/agyGemini4Models.json` 不变 |
| `src-tauri/src/agy_config.rs` | `read_gateway_settings()` 保留 `models.list[]` 所有额外字段；往返单测使用**内联脱敏 fixture**（不强依赖未跟踪 `docs/reference/`，剔除设备主机名字段，补齐 `gateway.enabled`/`apiKey` 断言） | 原有 `live_gateway_is_imported_as_the_current_key_card`、`supportsThinking: true` 语义与 `x-goog-api-key` 过滤不变 |
| `src-tauri/src/services/provider/agy_direct.rs` | `validate_gateway_options` 校验 `upstreamApiFormat`；`validate_model_options` 校验 `provider`/`thinkingBudget`/`supportsThoughtCirculation` | 既有 URL/Key/上下文比例校验不变 |
| `src-tauri/src/proxy/providers/transform_agy_responses.rs`（新建） | Chat ↔ Responses 请求/非流式/SSE 转换与全面单测 | 无 |
| `src-tauri/src/proxy/providers/mod.rs` | 导出 `pub mod transform_agy_responses;` | 不影响其他模块 |
| `src-tauri/src/proxy/providers/agy.rs` | 新增 `should_convert_chat_to_responses`、`resolve_responses_url` 及单测；同步模块注释 | 现有变体改写、`session_usage_id` 与 auth headers 不变 |
| `src-tauri/src/services/model_probe.rs` | `build_probe_url` 的 `OpenAiResponses` 分支复用 `resolve_responses_url`（保留既有全部单测行为） | 其他协议探测不变 |
| `src-tauri/src/proxy/forwarder.rs` | 接入 `agy_chat_to_responses` 的 URL/body/encoding 逻辑，及普通 Agy Gemini Chat 工具清洗 | 其他应用与普通透传路径不变 |
| `src-tauri/src/proxy/handlers.rs` | `handle_agy` 使用 `&ctx.provider` 接入 `handle_agy_responses_to_chat_transform`，新增回环集成测试 | `genai` 路径、聚合模式、模型列表代答不变 |
| `src-tauri/src/commands/model_probe.rs` | 修复 `AppType::Agy` 探测目标协议提取与单测 | 其他应用与官方卡拦截不变 |
| `src/components/providers/forms/AgyGatewayFields.tsx` | 新增 `upstreamApiFormat` 必填字段与 UI；导出 `mergeAgyModelsFromLiveConfig` 纯函数；同步旧注释 | 既有协议切换、模型列表编辑、高级选项不变 |
| `src/components/providers/forms/hooks/useAgyLiveConfig.ts` | 新增 `markProjectedDraft(draftRow)`（更新 `lastProjected.current`）以避免底部 JSON 编辑器自触发的 `draftKey` 变化导致 300ms 回环重投影 | 表单控件变更触发的重投影行为不变 |
| `src/components/providers/forms/ProviderForm.tsx` | 非官方 Agy 卡片始终渲染 `AgyConfigEditor`（支持空表单粘贴）；编辑器 `onChange` 同步调用 `mergeAgyModelsFromLiveConfig` 并跳过本次自触发重投影；`agyGatewayIssue` 与提交载荷均基于合并后草稿 | 其他应用表单行为不变 |
| `src/i18n/locales/zh.json` | 补充 `upstreamApiFormat` 文案与准确化 `effortVariantsHelp`（注：仓库不存在 `en.json`） | 不改动无关文案 |
| `tests/components/AgyGatewayFields.test.ts` | 同步既有 `toEqual` / 字面量调用断言（加 `upstreamApiFormat`）；补充 `mergeAgyModelsFromLiveConfig` 替换语义、非法 `maxTokens`/`maxOutputTokens` 保留、无变化引用不变、暂改短 `modelId` 经 `preservedRows` 恢复代理字段用例 | 保留既有断言覆盖强度 |
| `tests/components/ProviderForm.agyLiveConfig.test.tsx`（新建） | 渲染 `ProviderForm` + `AgyConfigEditor` + `useAgyLiveConfig`，实测空表单粘贴参考 JSON 形态 → 切换 `upstreamApiFormat` → 等待 300ms 重投影后不丢失 `provider`/`thinkingBudget`/`supportsThoughtCirculation` 与裸模型 ID，且非法 `maxTokens: 0` 会被前置校验拦截 | 不影响其他测试 |

## 7. 兼容性与风险

- **直连保真**：直连模式下不再为 `gemini-4-*` 添加后缀；若用户在直连下确实想用某个带后缀模型，仍可自行在模型列表中手写。
- **代理开关默认安全**：`upstreamApiFormat` 默认 `"passthrough"`，既有 OpenAI Chat 卡片不受影响；仅在用户主动选择 `OpenAI Responses API`（并配合如 `https://ag.fbox360.com/v1/codex`）时启用转换。
- **故障转移与重试**：`forwarder.rs` 的 `agy_chat_to_responses` 依赖 `provider` 自身配置，不会误改其他透传供应商的请求。
- **回环测试代理隔离**：所有集成测试均使用 `TestHome`、`#[serial]` 与 `reqwest::Client::builder().no_proxy()`。
- **残余风险**：Antigravity OpenAI 协议下本就无 `labels` 会话标识，代理模式成功用量仍沿用原有策略交由会话日志导入。`gemini-helium` 在 `ag.fbox360.com` 当前为上游无权限（400），不属于本地代码缺陷。

## 8. 验证方案

- **步骤 4 构建与测试命令**：
  - `cargo test --manifest-path src-tauri/Cargo.toml live::project::agy`
  - `cargo test --manifest-path src-tauri/Cargo.toml agy_config`
  - `cargo test --manifest-path src-tauri/Cargo.toml agy_direct`
  - `cargo test --manifest-path src-tauri/Cargo.toml transform_agy_responses`
  - `cargo test --manifest-path src-tauri/Cargo.toml proxy::providers::agy`
  - `cargo test --manifest-path src-tauri/Cargo.toml model_probe`
  - `cargo test --manifest-path src-tauri/Cargo.toml handle_agy`
  - `pnpm.cmd test:unit tests/components/AgyGatewayFields.test.ts`
  - 主代理汇总后统一跑 `pnpm.cmd typecheck`、`pnpm.cmd test:unit`、`cargo test --manifest-path src-tauri/Cargo.toml`、`git diff --check`。
- **步骤 5 执行效果验证**：
  1. 以 `docs/reference/gemini-code-1797924192401.json` 样本在隔离目录执行「读回 → 表单往返 → 校验 → 直连投影写盘」，断言输出 JSON 的 `gateway.url` 保留 `/v1`、全部模型为裸 ID 无后缀、`provider`/`supportsThinking`/`thinkingBudget`/`supportsThoughtCirculation` 无丢失。
  2. 运行本地 mock Responses 上游 + `handle_agy` 端到端回环测试：发 `/agy/v1/chat/completions`（含 `gemini-4-carbon@effort-medium`、`gemini-4-neon@effort-xhigh`、`gpt-6.3-astra@effort-low`、带布尔 enum 的 tool schema、流式与非流式，含上游忽略 `stream: true` 返回 JSON 以及 SSE 无 `event:` 行），断言上游收到 `/v1/codex/responses`、裸模型名、对应 `reasoning.effort`、清洗后 tool schema，客户端收到标准 OpenAI Chat 响应（含 `tool_calls`、`reasoning_content`、`usage`、`[DONE]`）。
  3. 检查 `model_probe` 对三种配置（`genai`、`openai` 透传、`openai` + `openai_responses`）提取的探测目标及 URL 拼接一致。

## 9. 实施清单

- [x] 修改 `src-tauri/src/live/project/agy.rs`（取消直连后缀、保留模型扩展字段、OpenAI 直连保留 `/v1`、新增 `UPSTREAM_API_FORMAT_*` 与 `row_upstream_api_format`、更新注释与 `gemini_4_publishes_suffixed_levels_when_direct`）。
- [x] 修改 `src-tauri/src/agy_config.rs`（读回保留扩展字段）与 `src-tauri/src/services/provider/agy_direct.rs`（校验 `upstreamApiFormat` 与扩展字段）；**R4 整改**：`agy_config.rs` 往返单测改为内联脱敏 fixture 并补齐 `gateway.enabled`/`apiKey` 断言。
- [x] 新建 `src-tauri/src/proxy/providers/transform_agy_responses.rs` 并在 `mod.rs` 注册；**R4 整改**：抽取 `allocate_tool_index` 修复空 `item_id` 索引碰撞，多条 `reasoning` 改为按单条 item 回退 `content`，并补单测。
- [x] 修改 `src-tauri/src/proxy/providers/agy.rs`、`src-tauri/src/services/model_probe.rs`、`src-tauri/src/proxy/forwarder.rs`、`src-tauri/src/proxy/handlers.rs`；**R4 整改**：`handle_agy_responses_to_chat_transform` 非流式调用 `terminal_hook` 前补齐 `terminal_value_response_succeeded(&parsed)` 判断并补单测。
- [x] 修复 `src-tauri/src/commands/model_probe.rs` 的 `AppType::Agy` 探测目标协议提取并补充单测。
- [x] 更新 `src/components/providers/forms/AgyGatewayFields.tsx`、`hooks/useAgyLiveConfig.ts`、`ProviderForm.tsx`、`src/i18n/locales/zh.json` 与 `tests/components/AgyGatewayFields.test.ts`；**R4 整改**：保留非法 `maxTokens`/`maxOutputTokens` 原值、无变化返回原引用、`ProviderForm.tsx` 加 `agyModelMetaBackupRef` 防逐键暂改短丢代理字段、对 `AgyGatewayFields.tsx` 执行 Prettier 格式化、新增 `tests/components/ProviderForm.agyLiveConfig.test.tsx`。
- [x] 运行 R4 整改后相关单测、`pnpm.cmd format:check`（确认本次改动文件全过）及 `git diff --check` 并汇报结果。
