# 技术设计方案 01：Claude 路由模式修复与后端能力改造

## 1. 方案基线与需求引用

- **制定日期**：2026-12-07
- **需求来源**：[../01_详细需求.md](../01_详细需求.md)（对应需求 5、需求 6 及需求 7 后端部分）
- **前置依赖**：无（本子方案为第 1 阶段，后续子方案 02 依赖本方案确定的字段契约）
- **基线现状**：当前分支 `dev`（基于 `3ddff9de` 之后的本地工作区；注意保留工作区 `src-tauri/src/proxy/forwarder.rs` 等已有未提交改动，不得覆盖或回滚）

## 2. 已确认的决定

| 决策项 | 确认结论 |
|---|---|
| 需求 5 保存时自动补齐三档模型 | 取消 `normalize_claude_models_in_value` 自动补齐 `ANTHROPIC_DEFAULT_HAIKU_MODEL`、`ANTHROPIC_DEFAULT_SONNET_MODEL`、`ANTHROPIC_DEFAULT_OPUS_MODEL` 的行为；仅保留废弃键 `ANTHROPIC_SMALL_FAST_MODEL` 的删除清理（仅当存在 `ANTHROPIC_SMALL_FAST_MODEL` 且三档均未设时可按需迁移或直接移除，不再因存在 `ANTHROPIC_MODEL` 而写回三档） |
| 需求 6 路由模式写入策略 | Claude 路由模式与聚合模式统一采用基于当前路由卡片完整 `settings_config` 的全量写入（`build_claude_proxy_whole_bytes` + `claude_direct::run_whole`），完整保留路由卡片自身非冲突配置、多模型 `modelPicker` 与 `modelSettings` |
| 需求 6 路由模式多模型请求转发 | `ModelMapping` 识别卡片配置的多模型列表（`meta.stack_models` 及 `settings_config.modelPicker.options`），命中列表中的模型直接透传原模型名，不被 `ANTHROPIC_MODEL` 默认值覆盖 |
| 需求 7 子代理思考强度契约与作用范围 | 路由模式读卡片 `meta.claude_subagent_reasoning_effort`，聚合模式读全局设置 `settings.claude_stack_subagent_reasoning_effort`；仅在路由/聚合模式下由本地代理通过子代理检测改写 `output_config.effort` 与 `thinking`，不影响主会话 |

## 3. 背景、目标与非目标

### 背景与目标

1. **消除保存后三档环境变量自动回写（需求 5）**：自 Claude 卡片改用 `modelPicker` + `modelSettings` 多模型配置后，用户在底部 JSON 删除 `ANTHROPIC_DEFAULT_HAIKU_MODEL` / `SONNET_MODEL` / `OPUS_MODEL` 并保存时，后端仍自动将三者重新补回。需要根除该行为。
2. **修复 Claude 路由模式（需求 6）**：此前仅将聚合模式（`stack.enabled == true`）改造为基于卡片全量配置写入并生成 `modelPicker` / `modelSettings`，而路由模式（`stack.enabled == false`）仍走旧的 `direct_patch` + 旧四档别名投影，导致切换至多模型路由卡片（如「公司账号-GPT/Gemini/DS」）时卡片原有字段丢失且 `/model` 无预期模型列表；同时转发层 `ModelMapping` 会把非首个模型回落覆盖为 `ANTHROPIC_MODEL`。需使路由模式在写盘和转发两条链路全面支持卡片完整配置与多模型列表。
3. **支持子代理思考强度后端存储与代理改写（需求 7 后端）**：为聚合设置与 Claude 卡片元数据增加子代理思考强度字段，并在本地代理转发 Claude 请求时精准识别子代理请求、按配置改写思考参数，兼容 Anthropic 原生、OpenAI Chat、OpenAI Responses 与 Gemini Native 四种上游协议。

### 非目标

- 不改动直连模式转发链路（直连不经本地代理，不模拟子代理思考强度）。
- 不改动 Codex / Antigravity / Claude Desktop 的路由或聚合逻辑。
- 不修改现有工作区 `forwarder.rs` / `response_check.rs` 中已有的未提交逻辑。

## 4. 现状与关键约束（基于源码证据）

1. **保存规范化污染（需求 5）**：
   - `src-tauri/src/services/provider/mod.rs` 中的 `ProviderService::add_claude_from_editor`、`ProviderService::update_claude_from_editor`、`ProviderService::update` 均调用 `ProviderService::normalize_provider_if_claude` -> `normalize_claude_models_in_value`。
   - `normalize_claude_models_in_value` 只要看到 `env.ANTHROPIC_MODEL` 存在，就会无条件补写缺失的 `ANTHROPIC_DEFAULT_HAIKU_MODEL`、`ANTHROPIC_DEFAULT_SONNET_MODEL`、`ANTHROPIC_DEFAULT_OPUS_MODEL`。
   - `src-tauri/src/services/provider/live.rs` 的导入路径也调用了 `normalize_claude_models_in_value`。
2. **Claude 路由模式写盘缺口（需求 6）**：
   - `src-tauri/src/mode/controller.rs` 的 `write_proxy` 中，`AppType::Claude` 分支仅在 `if stack.enabled` 时调用 `build_claude_proxy_whole_bytes` + `claude_direct::run_whole`；`else`（路由模式）仍调用 `direct_patch` + `claude_direct::run`，既不以 `route.settings_config` 全量为底（导致非关键字段丢失），又会清除 `CLAUDE_FLOOR_TOP` 中的 `modelPicker`。
   - `claude_contract` 在路由模式下收到空的 `published` 与 `stack_default = None`，仅走 `proxy_projection` 的旧四档 `proxy_model_fields`（写 `claude-opus-5` 等固定别名），不保留路由卡片自身的 `modelPicker` / `modelSettings`。
   - `build_claude_proxy_whole_bytes` 当前会无条件移除 `CLAUDE_CODE_FORK_SUBAGENT`（原本假设仅由聚合设置写入），若直接复用于路由模式会误删路由卡片自身配置的 `CLAUDE_CODE_FORK_SUBAGENT`。
   - `contract::claude` 仅对 `projection.{top, env, exclusive}` 做哈希；全量覆写模式下若卡片的非 floor 字段（如 `skipWebFetchPreflight`、`attribution`、自定义 `env`）发生变更或切换至另一张仅非 floor 字段不同的卡片，`contract.key` 不会变化，导致 `unchanged == true` 从而漏写 `settings.json`。
3. **Claude 路由模式请求转发缺口（需求 6）**：
   - `src-tauri/src/proxy/forwarder.rs` 对非 Stack 请求调用 `super::model_mapper::apply_model_mapping(body, provider)`。
   - `src-tauri/src/proxy/model_mapper.rs` 的 `ModelMapping::map_model` 仅匹配 `fable/haiku/opus/sonnet` 子串与 `subagent_model`，其余任意模型名均落入 `if let Some(ref m) = self.default_model { return m.clone(); }`，导致多模型路由卡片中选中的非首个模型（如 `gemini-*`、`deepseek-*`）被强制改写回 `ANTHROPIC_MODEL`。
4. **子代理识别与思考强度链路（需求 7）**：
   - `src-tauri/src/proxy/copilot_optimizer.rs` 已有成熟的子代理请求检测函数 `detect_subagent(body: &Value) -> bool`，同时支持信号 1（`system` 与 `messages[].role=="user"` 中的 `__SUBAGENT_MARKER__`）及信号 2（`metadata.user_id` 包含 `_agent_`）。
   - `src-tauri/src/proxy/forwarder.rs` 在 Claude 协议转换（`transform_claude_request_for_api_format`）之前处于统一 Anthropic 请求体阶段；下游 `claude_reasoning::plan`（OpenAI Chat/Responses）、`transform::resolve_reasoning_effort` 与 `transform_gemini::requested_thinking`（Gemini Native）均优先读取 `output_config.effort` 与 `thinking.type`。
   - `src-tauri/src/settings.rs` 已持久化 `claude_stack_subagent_model`、`claude_stack_subagent_model_force`、`claude_stack_disable_fork_subagent`；`src-tauri/src/provider.rs` 的 `ProviderMeta` 已有 `claude_reasoning_effort` 与 `stack_models`。

## 5. 设计决策与冲突说明

### 5.1 取消 `normalize_claude_models_in_value` 自动补齐三档模型

- 修改 `src-tauri/src/services/provider/mod.rs::normalize_claude_models_in_value`：
  - 不再根据 `ANTHROPIC_MODEL` 自动写入 `ANTHROPIC_DEFAULT_HAIKU_MODEL`、`ANTHROPIC_DEFAULT_SONNET_MODEL`、`ANTHROPIC_DEFAULT_OPUS_MODEL`。
  - 仅在检测到已废弃的 `ANTHROPIC_SMALL_FAST_MODEL` 时将其移除（若 `ANTHROPIC_DEFAULT_HAIKU_MODEL` 缺失且无 `modelPicker`，可仅把 `ANTHROPIC_SMALL_FAST_MODEL` 迁移到 `ANTHROPIC_DEFAULT_HAIKU_MODEL` 后删旧键；若本来就不存在 `ANTHROPIC_SMALL_FAST_MODEL`，则不对 `env` 做任何自动增补，直接返回 `false`）。
- **冲突说明**：旧版单元测试可能断言“仅有 `ANTHROPIC_MODEL` 时自动补齐三档 `ANTHROPIC_DEFAULT_*_MODEL`”；由于该旧逻辑与当前多模型卡片（`modelPicker` + `ANTHROPIC_MODEL`）规范及需求 5 明确冲突，本次同步更新对应单元测试以反映新契约。

### 5.2 修复 Claude 路由模式写盘与契约计算

1. **路由模式多模型投影辅助**：
   - 在 `src-tauri/src/mode/controller.rs` 新增辅助逻辑提取路由卡片的多模型配置（仅在 `!stack.enabled` 时使用）：
     - 若 `route.meta.stack_models` 非空：按 `route.meta.stack_models` 生成路由模式下的 `modelPicker`（`replaceBuiltInOptions: true`，`options` 使用原始模型 ID，勾选 `one_m` 时带 `[1m]`，不加 `ccs-claude-<key>--` 前缀；`label` 取 `display_name` 或模型名；`description` 使用 `stack::provider_model_description` 格式化）与合并后的 `modelSettings`（融合卡片原 `modelSettings` 与各项 `auto_compact_window`）。
     - 若 `route.meta.stack_models` 为空，但 `route.settings_config.modelPicker.options` 为非空数组：直接保留卡片自身的 `modelPicker` 与 `modelSettings`。
     - 上述两种多模型路由场景下：
       - `projection.env` 写入 `ANTHROPIC_BASE_URL` = `proxy_url`、占位凭据 = `PROXY_MANAGED`、`ANTHROPIC_MODEL` = 首个模型 ID（或卡片原 `ANTHROPIC_MODEL`），并将四档别名（`ANTHROPIC_DEFAULT_HAIKU/SONNET/OPUS/FABLE_MODEL` + `_NAME`）指向该默认模型（仅写入代理投影的 `settings.json`，绝不回写数据库卡片行），确保 Claude Code 内置 Default 行与 `--model` 别名不落空；
       - 保留卡片自身的 `CLAUDE_CODE_SUBAGENT_MODEL`（原样透传，不做 `claude-opus-5-5` 改写以免破坏非 Claude 模型 ID）、`CLAUDE_CODE_SUBAGENT_MODEL_FORCE` 与 `CLAUDE_CODE_FORK_SUBAGENT`。
     - 若卡片既无 `meta.stack_models` 也无 `modelPicker.options`（纯旧四档卡片）：沿用现有 `proxy_projection(..., stack_default: None)` 的四档代理别名行为，同时保留卡片自身非冲突配置与 `CLAUDE_CODE_FORK_SUBAGENT`。
2. **统一全量写盘与准确契约摘要**：
   - 调整 `build_claude_proxy_whole_bytes(route, projection, replace_model_settings, strip_fork_subagent)`：
     - `stack.enabled == true`（聚合模式）传 `strip_fork_subagent = true`（由全局聚合设置接管 `CLAUDE_CODE_FORK_SUBAGENT`）；
     - `stack.enabled == false`（路由模式）传 `strip_fork_subagent = false`（完整保留路由卡片自身的 `CLAUDE_CODE_FORK_SUBAGENT`）。
   - `write_proxy` 的 `AppType::Claude` 分支无论 `stack.enabled` 为 `true` 还是 `false`，均调用 `build_claude_proxy_whole_bytes` 生成最终 `bytes`，再通过 `claude_direct::run_whole` 写入。
   - 使用 `contract::claude_whole(&projection, &bytes)`（或在 `contract.key` 计算中纳入 `sha256_hex(&bytes)`），确保当路由卡片或聚合默认卡片的任意配置字段（含非 floor 字段如 `skipWebFetchPreflight`、自定义 `env`、`modelPicker`、`modelSettings`）发生变化或切换卡片时，都能准确识别变更并触发写盘；字节完全相同时依然跳过冗余写入。
- **冲突说明**：与既有 `mode/controller.rs` 注释“路由模式通过 `direct_patch` 增量修补且不碰非关键字段”存在冲突（原约定基于旧版共享 live 模型）。自 `TaskList/20261206-01` 确立“卡片配置全量独有、全量覆写”后，路由模式遗留的 `direct_patch` 路径成为本次需求 6 的直接根因，本次统一为基于目标卡片的全量覆写并同步更新注释与单测。

### 5.3 修复 `ModelMapping` 路由模式多模型透传

- 在 `src-tauri/src/proxy/model_mapper.rs` 的 `ModelMapping` 结构体新增 `pub listed_models: Vec<String>`：
  - `ModelMapping::from_provider` 收集：
    - `provider.meta.stack_models` 中各条目的基础模型名（去掉 `[1m]`/`[1M]` 后缀并 `trim`）；
    - `provider.settings_config.modelPicker.options[].model` 中各条目的基础模型名（去重）。
  - `ModelMapping::map_model(&self, original_model: &str)` 优先判断：
    - 若 `strip_one_m_suffix_for_upstream(original_model).trim()` 命中 `self.listed_models`（精确匹配），直接返回 `original_model.to_string()`（不触发后续 `haiku/sonnet/opus/fable` 子串劫持或 `default_model` 覆盖）。
    - 其余逻辑（四档代理别名映射、`subagent_model` 保留、`default_model` 兜底）保持不变。

### 5.4 子代理思考强度持久化与代理层统一改写

1. **配置与元数据字段**：
   - `src-tauri/src/settings.rs`：`AppSettings` 新增字段：
     ```rust
     #[serde(default, skip_serializing_if = "Option::is_none")]
     pub claude_stack_subagent_reasoning_effort: Option<String>,
     ```
     新增读取辅助 `pub fn claude_stack_subagent_reasoning_effort() -> Option<String>`（trim 过滤空串，仅接受 `"off" | "low" | "medium" | "high" | "xhigh" | "max"`）。
   - `src-tauri/src/provider.rs`：`ProviderMeta` 新增字段：
     ```rust
     #[serde(rename = "claudeSubagentReasoningEffort", skip_serializing_if = "Option::is_none")]
     pub claude_subagent_reasoning_effort: Option<String>,
     ```
   - `src-tauri/src/commands/settings.rs`：`save_settings` 中 `claude_stack_subagent_reasoning_effort` 只影响代理运行期请求改写，无需重写 `settings.json`（保留正常保存与热生效即可）。
2. **代理层识别与改写**：
   - 将 `src-tauri/src/proxy/copilot_optimizer.rs::detect_subagent` 提升为 `pub(crate) fn detect_subagent(body: &Value) -> bool`。
   - 在 `src-tauri/src/proxy/providers/claude_reasoning.rs` 新增：
     - `pub(crate) fn normalize_subagent_effort(raw: Option<&str>) -> Option<&'static str>`：校验并规范化为 `"off" | "low" | "medium" | "high" | "xhigh" | "max"`。
     - `pub(crate) fn apply_subagent_effort_override(body: &mut Value, effort: &str) -> bool`：
       - 若 `effort == "off"`：写入 `body["thinking"] = json!({ "type": "disabled" })`，并删除 `body["output_config"]["effort"]`（若 `output_config` 变空则一并删除）。
       - 若 `effort` 为 `"low" | "medium" | "high" | "xhigh" | "max"`：
         - 若 `body.pointer("/thinking/type")` 缺失或为 `"disabled"`，写入 `body["thinking"] = json!({ "type": "adaptive" })`；
         - 写入 `body["output_config"]["effort"] = json!(effort)`（保持 `output_config` 其他字段不丢失）。
   - 在 `src-tauri/src/proxy/forwarder.rs` 的 `forward_attempt` 中，位于模型映射完成之后、`if needs_transform` 之前（对 `matches!(app_type, AppType::Claude)`）：
     - 解析生效的子代理思考强度目标：
       - 若 `crate::mode::stack::stack_mode_now(&AppType::Claude)` 为 `true`（聚合模式），取 `crate::settings::claude_stack_subagent_reasoning_effort()`；
       - 否则（路由模式），取 `provider.meta.as_ref().and_then(|m| m.claude_subagent_reasoning_effort.as_deref()).map(str::to_string)`。
     - 当目标值有效且 `super::copilot_optimizer::detect_subagent(&mapped_body)` 为 `true` 时，调用 `super::providers::claude_reasoning::apply_subagent_effort_override(&mut mapped_body, target)` 并记录 debug 日志。
     - 因为该步骤发生在协议转换之前，Anthropic 原生直通、OpenAI Chat、OpenAI Responses 和 Gemini Native 四条转发路径全部自动消费更新后的 `thinking` 与 `output_config.effort`；对于 Anthropic 原生直通 DeepSeek 的场景，`off` 路径已清理 `output_config.effort`，不会触发 `thinking: disabled` 与 `effort` 互斥报错。

## 6. 预计改动文件与符号清单

| 文件路径 | 修改职责 | 不可破坏的既有行为 |
|---|---|---|
| `src-tauri/src/services/provider/mod.rs` | 修改 `normalize_claude_models_in_value`，取消基于 `ANTHROPIC_MODEL` 自动补齐三档模型环境变量 | 废弃字段 `ANTHROPIC_SMALL_FAST_MODEL` 的清理逻辑保持安全 |
| `src-tauri/src/mode/contract.rs` | 新增或扩展 `contract::claude_whole`（将最终写入字节摘要计入 `contract.key`） | `contract::claude` 既有单元测试与非 Claude 应用契约保持不变 |
| `src-tauri/src/mode/controller.rs` | 修改 `write_proxy`（Claude 路由模式改走 `build_claude_proxy_whole_bytes` + `run_whole`）、新增路由多模型投影辅助、扩展 `build_claude_proxy_whole_bytes` 保留路由卡片 `CLAUDE_CODE_FORK_SUBAGENT` | 聚合模式（Stack）现有写盘、成员开关合并与聚合子代理逻辑不退化 |
| `src-tauri/src/proxy/model_mapper.rs` | `ModelMapping` 新增 `listed_models`（读取 `meta.stack_models` 与 `modelPicker.options`），`map_model` 优先放行列表内模型 | 传统四档别名卡片映射、`subagent_model` 与 `[1m]` 剥离逻辑保持不变 |
| `src-tauri/src/settings.rs` | `AppSettings` 新增 `claude_stack_subagent_reasoning_effort` 字段及 getter | 旧 `settings.json` 反序列化向后兼容（`#[serde(default)]`） |
| `src-tauri/src/provider.rs` | `ProviderMeta` 新增 `claude_subagent_reasoning_effort` 字段 | 旧数据库 `meta` JSON 反序列化向后兼容 |
| `src-tauri/src/proxy/copilot_optimizer.rs` | 将 `detect_subagent` 可见性改为 `pub(crate)` | Copilot 分类优化器原有行为完全不变 |
| `src-tauri/src/proxy/providers/claude_reasoning.rs` | 新增 `normalize_subagent_effort` 与 `apply_subagent_effort_override` 及单元测试 | 现有 `plan` / `apply` 厂商档位换算逻辑不变 |
| `src-tauri/src/proxy/forwarder.rs` | 在 Claude 转发转换前接入子代理思考强度覆盖（保留工作区已有未提交改动） | 主对话请求、Codex/Agy/Claude Desktop 转发及工作区已有修改完全不受影响 |

## 7. 兼容性与风险

- **数据兼容**：新增的 `settings.claude_stack_subagent_reasoning_effort` 与 `meta.claudeSubagentReasoningEffort` 均为 `Option<String>` 且带 `#[serde(default, skip_serializing_if = "Option::is_none")]`，老数据零迁移成本。
- **路由模式旧四档卡片兼容**：未配置 `meta.stack_models` 且无 `modelPicker.options` 的老卡片仍保留原有四档别名映射，仅把写盘基底改为目标卡片全量配置，老用户平滑过渡。
- **子代理检测边界风险**：若某第三方客户端既不注入 `__SUBAGENT_MARKER__` 也不在 `metadata.user_id` 中包含 `_agent_`，代理将按普通主对话处理（安全退化为不覆盖，绝不误伤主会话）。
- **工作区保护风险**：`src-tauri/src/proxy/forwarder.rs` 等文件当前有未提交的本地改动，实施时必须做最小增量编辑，禁止 `git checkout` / 整文件覆盖。

## 8. 验证方案

1. **Rust 单元测试**：
   - `cargo test --manifest-path src-tauri/Cargo.toml normalize_claude_models`
   - `cargo test --manifest-path src-tauri/Cargo.toml model_mapper`
   - `cargo test --manifest-path src-tauri/Cargo.toml claude_reasoning`
   - `cargo test --manifest-path src-tauri/Cargo.toml mode::controller`
   - `cargo test --manifest-path src-tauri/Cargo.toml proxy::forwarder`
2. **新增覆盖用例**：
   - `normalize_claude_models_in_value`：仅有 `ANTHROPIC_MODEL` 且删掉三档后不再补回三档；
   - `mode::controller`：Claude 路由模式切换至多模型卡片（含自定义非 floor 字段与 `modelPicker`/`modelSettings`）后，`settings.json` 保留原卡片配置并写出预期 `modelPicker`/`modelSettings`，且切到另一张仅非 floor 字段不同的卡片会触发重写；
   - `model_mapper`：多模型卡片中选中非首个模型（含 `gemini-*`、`deepseek-*`、`claude-opus-*`）时原样透传不被 `ANTHROPIC_MODEL` 覆盖；
   - `claude_reasoning::apply_subagent_effort_override` & `forwarder`：带 `__SUBAGENT_MARKER__` 的子代理请求按 `off` / `low` / `high` / `max` 正确改写思考参数，普通主对话请求原样不受影响。

## 9. 实施清单

- [x] 修改 `src-tauri/src/services/provider/mod.rs` 的 `normalize_claude_models_in_value` 并更新/新增单测
- [x] 修改 `src-tauri/src/mode/contract.rs` 与 `src-tauri/src/mode/controller.rs`，使 Claude 路由模式统一走全量构建写盘、保留路由卡片配置及多模型 `modelPicker`/`modelSettings`、`CLAUDE_CODE_FORK_SUBAGENT`，并用完整字节摘要参与契约比对
- [x] 修改 `src-tauri/src/proxy/model_mapper.rs`，识别卡片 `meta.stack_models` 与 `modelPicker.options` 并在映射时直接放行
- [x] 在 `src-tauri/src/settings.rs` 与 `src-tauri/src/provider.rs` 新增子代理思考强度持久化字段与读取辅助
- [x] 公开 `src-tauri/src/proxy/copilot_optimizer.rs::detect_subagent`，在 `src-tauri/src/proxy/providers/claude_reasoning.rs` 实现 `apply_subagent_effort_override`，并接入 `src-tauri/src/proxy/forwarder.rs`（严格保留已有未提交改动）
- [x] 补充并运行上述 Rust 单元测试全部通过
