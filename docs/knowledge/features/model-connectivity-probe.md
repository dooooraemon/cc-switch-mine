---
id: "FEATURE-MODEL-CONNECTIVITY-PROBE"
title: "模型级最小推理连通性探测"
document_type: "feature"
status: "draft"
targets:
  - "ALL"
keywords:
  - "模型连通性测试"
  - "测试可用模型"
  - "model_probe"
  - "probe_models_for_config"
  - "probe_provider_models"
  - "ProviderModelProbeDialog"
  - "ProbeModelsPicker"
  - "commonProbeModels"
  - "远端探针候选"
  - "useCommonProbeModelGroups"
  - "claude-opus-5-6"
  - "resolve_responses_url"
source_files:
  - "src-tauri/src/services/model_probe.rs"
  - "src-tauri/src/commands/model_probe.rs"
  - "src-tauri/src/lib.rs"
  - "src/lib/api/model-probe.ts"
  - "src/utils/providerModels.ts"
  - "src/config/commonProbeModels.ts"
  - "src-tauri/src/proxy/providers/agy.rs"
  - "src/lib/presetRegistry.ts"
  - "src/components/providers/ProviderModelProbeDialog.tsx"
  - "src/components/providers/ProviderCardActions.tsx"
  - "src/components/providers/ProviderCard.tsx"
  - "src/components/providers/ProviderList.tsx"
  - "src/components/providers/forms/ProbeModelsPicker.tsx"
entry_symbols:
  - "probe_models"
  - "build_probe_url"
  - "extract_provider_probe_target"
  - "resolve_responses_url"
  - "ProbeProtocol"
  - "ModelProbeConfig"
  - "ModelProbeResult"
  - "probe_models_for_config"
  - "probe_provider_models"
  - "probeModelsForConfig"
  - "probeProviderModels"
  - "supportsModelConnectivityTest"
  - "extractProviderModels"
  - "getCommonProbeModelGroups"
  - "useCommonProbeModelGroups"
  - "claude-opus-5-6"
  - "resolve_responses_url"
  - "ProbeVendorKey"
  - "ProviderModelProbeDialog"
  - "ProbeModelsPicker"
related_documents:
  - "../CATALOG.md"
  - "./provider-preset-and-edit-sync.md"
  - "./preset-manifest-hot-update.md"
last_verified: "2026-12-22"
source_revision: "unavailable"
verified_by: "project-docs 后台增量同步"
verification_scope: "2026-12-22 仅增量静态核对；测试结论引用任务归档，未重跑或进行实机验证"
invalidated_by:
  - "src-tauri/src/services/model_probe.rs"
  - "src-tauri/src/commands/model_probe.rs"
  - "src-tauri/src/proxy/providers/agy.rs"
  - "src/lib/api/model-probe.ts"
  - "src/utils/providerModels.ts"
  - "src/config/commonProbeModels.ts"
  - "src-tauri/src/proxy/providers/agy.rs"
  - "src/lib/presetRegistry.ts"
---

# 模型级最小推理连通性探测

## 1. 一句话结论

通过向目标上游发起最小非流式推理请求（`max_tokens: 16` / `max_output_tokens: 16`），验证供应商的 URL、鉴权、协议格式与指定模型的端到端可用性，同时服务于**卡片右侧「模型连通性测试」弹窗**与**编辑页「测试可用模型」选择器**。

## 2. 目标与边界

### 2.1 功能目标
- 支持四类上游协议探测：`Anthropic`（`/v1/messages`）、`OpenAiChat`（`/v1/chat/completions`）、`OpenAiResponses`（`/v1/responses`）、`GeminiNative`（`:generateContent`）。
- 卡片列表场景：从数据库读取已保存供应商配置与模型列表，支持一键并发测试全部模型及单模型重测，展示通/不通状态、耗时与错误摘要。
- 编辑表单场景：不依赖 `/v1/models` 通道，按常见厂商分组（Claude / GPT / Gemini / DeepSeek）或手动追加模型名，对当前表单草稿配置并发探测并将通过的模型一键添加到卡片模型列表。候选来源汇总内置主流模型、当前有效预设已收录模型（内置基线 + 预设清单热更新增量）以及远端 `commonProbeModels`；未知远端分组以 `remote:<分组名>` 保留为独立厂商分组。

### 2.2 非目标（不负责内容）
- 不替代原有 `stream_check_provider` 端点可达性检测与卡片 `⋯` 菜单入口。
- **绝不触碰故障转移熔断器**：仅作为只读/诊断性探针使用。
- 不支持官方账号卡与托管 OAuth 卡（前后端均显式拦截）。

## 3. 适用范围与入口映射

| 场景 | 适用范围 | 前端入口 | 后端 Tauri 命令 | 凭据来源 | 验证状态 |
|---|---|---|---|---|---|
| 卡片右侧测试 | 非官方、非托管 OAuth 且属于 `claude` / `codex` / `claude-desktop` / `agy` | `ProviderCardActions` -> `ProviderModelProbeDialog` -> `probeProviderModels` | `probe_provider_models` | 数据库已保存的 `Provider` 配置 | 仅静态核对 |
| 编辑页获取可用模型 | 配置了 Base URL 与 API Key（或自定义请求头）的编辑/新建表单 | `ProbeModelsPicker` -> `probeModelsForConfig` | `probe_models_for_config` | 当前表单实时草稿（`ProbeConfigSnapshot`） | 仅静态核对 |

## 4. 端到端执行链路

1. **前端触发与资格校验**：
   - 卡片列表通过 `supportsModelConnectivityTest` 过滤不支持的应用与官方/托管 OAuth 卡片；点击后由 `extractProviderModels` 提取卡片已配置模型并打开 `ProviderModelProbeDialog`，使用请求序号（`sessionSeqRef` / `modelSeqRef`）丢弃关闭或重测后的过期响应。
   - 编辑页 `ProbeModelsPicker` 从 `useCommonProbeModelGroups` 获取分组候选模型（内置模型 + 有效预设模型 + 远端 `commonProbeModels`，去重保序），校验当前表单 `baseUrl` 与凭据非空后打开弹窗，单次最多选择 `50` 个模型。
2. **后端参数解析与目标提取**：
   - `probe_provider_models` 通过 `extract_provider_probe_target` 再次校验 `is_disallowed_for_probe`，并按 `AppType` 与适配器提取 `base_url`、`api_key`、`api_format`、`is_full_url`、`api_key_field`、`custom_user_agent` 及 `local_proxy_request_overrides` 请求头。
   - `probe_models_for_config` 直接使用前端传入的草稿参数。
3. **并发探测与响应归并**：
   - `model_probe::probe_models` 使用 `tokio::sync::Semaphore` 控制并发（默认 `DEFAULT_PROBE_CONCURRENCY = 4`，上限 `MAX_PROBE_CONCURRENCY = 6`；模型数上限 `MAX_PROBE_MODELS = 50`；单模型超时默认 `DEFAULT_PROBE_TIMEOUT_SECS = 15` 秒，上限 `MAX_PROBE_TIMEOUT_SECS = 60` 秒）。
   - `build_probe_url` 按协议与 `is_full_url` 构造探测 URL。
   - 返回 `Vec<ModelProbeResult>`，包含 `model`、`success`、`latencyMs`、`httpStatus`、`message` 及可选 `errorKind`。

## 5. 异常路径与关键约束

- **OpenAI Chat 推理模型兼容**：当 `OpenAiChat` 返回 400 且错误文本提示需要 `max_completion_tokens` 时，自动切换为 `max_completion_tokens: 16` 重试一次。
- **凭据脱敏**：后端返回错误摘要前，统一将 `api_key` 及自定义请求头中的敏感值脱敏（替换为 `[REDACTED]`），严禁将凭据泄露到前端错误消息中。
- **熔断器隔离**：探测失败或超时仅在返回结果中体现，不修改代理故障转移熔断器状态，也不写入数据库或 Live 配置文件。
- **候选模型去重与分组**：`buildCommonProbeModelGroups` 按模型名去重保序；`claude`/`anthropic`、`gpt`/`openai`、`gemini`/`google`、`deepseek` 等远端分组名映射到已知厂商，无法归类时使用 `remote:<分组名>`，不影响内置分组。

## 6. 验证方法与待确认项

### 6.1 验证方法
- 后端单元测试：`cargo test --manifest-path src-tauri/Cargo.toml model_probe`
- 前端类型检查与单测：`pnpm typecheck`、`pnpm test:unit`

### 6.2 待确认项与残余风险
- 本文档基于源码静态核对撰写，上述测试命令与端到端实测结果需以实际执行记录为准。
- 探针候选中的预设模型来自当前有效预设快照，其更新时机与安全边界见 [preset-manifest-hot-update.md](./preset-manifest-hot-update.md)。

## 2026-12-19 Helium 候选增量

`src/config/commonProbeModels.ts` 的 `BUILTIN_VENDOR_MODELS.gemini` 新增 `gemini-helium`，沿用现有注册表合并去重，不改变探测协议或成功判定。清单中的 `commonProbeModels` 仍为空；模型出现于候选不代表中转已经开通，实际可用性须按供应商探测。路由、思考档位及估价见 [预设与编辑同步](./provider-preset-and-edit-sync.md)。

本节依据当前源码差异与 `TaskList/20261219-02-CLI副本与模型预设改造/03_收尾汇报.md` 增量维护；本次未重跑测试或构建，归档测试结果不代表真实升级或模型 API 实测，状态保持 `draft`。

## 2026-12-22 增量：Opus 5.6 候选与 Antigravity 探测协议对齐

- **内置探针候选**：`src/config/commonProbeModels.ts` 的 `BUILTIN_VENDOR_MODELS.claude` 首位新增 `"claude-opus-5-6"`，离线/无清单场景亦可选择并按既有合并规则去重。
- **Antigravity 目标协议提取**：`src-tauri/src/commands/model_probe.rs` 中 `extract_provider_probe_target` 的 `AppType::Agy` 分支不再硬编码 `GeminiAdapter` / `"gemini_native"`，改为读取 `row_wire_protocol` 与 `row_upstream_api_format`：
  - `wireProtocol == "openai"` 且 `upstreamApiFormat == "openai_responses"` → `api_format: "openai_responses"`（`GOOGLE_GEMINI_BASE_URL` 必填）；
  - `wireProtocol == "openai"`（其余/透传）→ `api_format: "openai_chat"`（`GOOGLE_GEMINI_BASE_URL` 必填）；
  - 其余（`genai`）→ `api_format: "gemini_native"`（缺失地址时回落 `DEFAULT_GEMINI_BASE_URL`）。
- **Responses 探测 URL 与代理共用解析**：`src-tauri/src/services/model_probe.rs` 的 `build_probe_url` 在 `ProbeProtocol::OpenAiResponses` 分支直接复用 `crate::proxy::providers::agy::resolve_responses_url(raw, None)`，避免探测与代理层地址规则分叉（支持 `/responses` 原样保留、`/v1` 追加 `/responses`、纯 origin 追加 `/v1/responses`、其他非空路径如 `/v1/codex` 追加 `/responses`）。

本节依据当前源码差异与 `TaskList/20261222-01-Opus5.6与Antigravity代理改造/03_收尾汇报.md` 增量维护；本次未重跑测试或构建，未进行真实线上 API 实测，状态保持 `draft`。
