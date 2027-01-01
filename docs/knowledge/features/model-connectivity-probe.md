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
  - "客户端请求伪装"
  - "ProbeClientProfile"
  - "ResolvedClientIdentity"
  - "resolve_probe_client_profile"
  - "resolve_client_identity"
  - "merge_provider_probe_headers"
  - "CLAUDE_CODE_BETA"
  - "CLAUDE_CODE_SYSTEM_IDENTITY"
source_files:
  - "src-tauri/src/services/model_probe.rs"
  - "src-tauri/src/commands/model_probe.rs"
  - "src-tauri/src/commands/tool_version.rs"
  - "src-tauri/src/commands/mod.rs"
  - "src-tauri/src/proxy/forwarder.rs"
  - "src-tauri/src/proxy/forwarder/headers.rs"
  - "src-tauri/src/proxy/forwarder/request_body.rs"
  - "src-tauri/src/lib.rs"
  - "src/lib/api/model-probe.ts"
  - "src/lib/api/model-probe.test.ts"
  - "src/utils/providerModels.ts"
  - "src/config/commonProbeModels.ts"
  - "src-tauri/src/proxy/providers/agy.rs"
  - "src/lib/presetRegistry.ts"
  - "src/components/providers/ProviderModelProbeDialog.tsx"
  - "src/components/providers/ProviderCardActions.tsx"
  - "src/components/providers/ProviderCard.tsx"
  - "src/components/providers/ProviderList.tsx"
  - "src/components/providers/forms/ProbeModelsPicker.tsx"
  - "src/components/providers/forms/ClaudeFormFields.tsx"
  - "src/components/providers/forms/ClaudeDesktopProviderForm.tsx"
  - "src/components/providers/forms/CodexFormFields.tsx"
  - "src/components/providers/forms/GeminiFormFields.tsx"
entry_symbols:
  - "probe_models"
  - "probe_models_with_identity"
  - "validate_probe_headers_input"
  - "build_probe_url"
  - "build_probe_headers"
  - "build_probe_payload"
  - "extract_provider_probe_target"
  - "resolve_provider_probe_client_profile"
  - "merge_provider_probe_headers"
  - "resolve_responses_url"
  - "ProbeProtocol"
  - "ProbeClientProfile"
  - "ResolvedClientIdentity"
  - "resolve_probe_client_profile"
  - "resolve_client_identity"
  - "sanitize_cli_version"
  - "detect_cli_version_sync"
  - "CLAUDE_CODE_BETA"
  - "CLAUDE_CODE_SYSTEM_IDENTITY"
  - "extract_version"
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
  - "ProbeVendorKey"
  - "ProviderModelProbeDialog"
  - "ProbeModelsPicker"
related_documents:
  - "../CATALOG.md"
  - "./provider-preset-and-edit-sync.md"
  - "./preset-manifest-hot-update.md"
last_verified: "2027-01-02"
source_revision: "91331cd87+uncommitted"
verified_by: "project-docs 后台增量同步（子代理）"
verification_scope: "2027-01-02 仅增量静态核对；测试与回环捕获结论引用任务归档，本轮未重跑或进行真实公网网关、WSL CLI 版本读取及 GUI 手工点测"
invalidated_by:
  - "src-tauri/src/services/model_probe.rs"
  - "src-tauri/src/commands/model_probe.rs"
  - "src-tauri/src/commands/tool_version.rs"
  - "src-tauri/src/proxy/forwarder.rs"
  - "src-tauri/src/proxy/forwarder/headers.rs"
  - "src-tauri/src/proxy/forwarder/request_body.rs"
  - "src-tauri/src/proxy/providers/agy.rs"
  - "src/lib/api/model-probe.ts"
  - "src/utils/providerModels.ts"
  - "src/config/commonProbeModels.ts"
  - "src/lib/presetRegistry.ts"
  - "src/components/providers/forms/ProbeModelsPicker.tsx"
  - "src/components/providers/forms/ClaudeFormFields.tsx"
  - "src/components/providers/forms/ClaudeDesktopProviderForm.tsx"
  - "src/components/providers/forms/CodexFormFields.tsx"
  - "src/components/providers/forms/GeminiFormFields.tsx"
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
   - `probe_provider_models` 通过 `extract_provider_probe_target` 再次校验 `is_disallowed_for_probe`，按 `AppType` 与适配器提取 `base_url`、`api_key`、`api_format`、`is_full_url`、`api_key_field`、`custom_user_agent`，通过 `resolve_provider_probe_client_profile` 读取 `meta.impersonate_claude_code` 解析客户端身份，并通过 `merge_provider_probe_headers` 汇总 `local_proxy_request_overrides` 与 `AppType::Agy` 的 `row_custom_headers` 请求头。
   - `probe_models_for_config` 使用前端传入的草稿参数（含可选 `appType` 与 `impersonateClaudeCode`），经 `parse_optional_app_type` 与 `resolve_probe_client_profile` 解析客户端身份。
3. **快速失败校验、客户端身份解析与并发探测**：
   - `model_probe::probe_models` 依次执行 `normalize_models`、`validate_probe_headers_input` 与首个 URL 的 `build_probe_url` 预检，确保非法输入在拉起 CLI 版本探测前快速失败；随后调用 `resolve_client_identity` 获取版本号与批次会话标识，并交由 `build_probe_headers` / `build_probe_payload` 构造客户端伪装请求（详见下文「2027-01-02 增量：客户端请求伪装改造」）。
   - 使用 `tokio::sync::Semaphore` 控制并发（默认 `DEFAULT_PROBE_CONCURRENCY = 4`，上限 `MAX_PROBE_CONCURRENCY = 6`；模型数上限 `MAX_PROBE_MODELS = 50`；单模型超时默认 `DEFAULT_PROBE_TIMEOUT_SECS = 15` 秒，上限 `MAX_PROBE_TIMEOUT_SECS = 60` 秒）。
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

## 2027-01-02 增量：客户端请求伪装改造

### 范围与默认规则
- 默认对模型级最小推理连通性探测（卡片弹窗 `probe_provider_models` 与编辑页草稿 `probe_models_for_config`）启用客户端请求伪装，**不新增 UI 开关**，保持非流式最小探测、熔断器隔离与官方/托管 OAuth 拦截不变；**不改动** `stream_check`、`model_fetch` 与代理转发行为（代理层 `CLAUDE_CODE_USER_AGENT` 字符串保持原值）。
- **共享常量与工具重导出**：
  - `src-tauri/src/proxy/forwarder.rs` 重导出 `pub(crate) use headers::CLAUDE_CODE_BETA`（值 `"claude-code-20250219"`，自 `anthropic_beta_value` 局部定义上提）与 `pub(crate) use request_body::CLAUDE_CODE_SYSTEM_IDENTITY`（值 `"You are Claude Code, Anthropic's official CLI for Claude."`）。
  - `src-tauri/src/commands/mod.rs` 重导出 `pub(crate) use misc::tool_version::extract_version`。

### 客户端身份映射（`ProbeClientProfile`）
`resolve_probe_client_profile(app_type, protocol, impersonate_claude_code)` 按来源应用、协议与开关映射：
- `Claude` / `ClaudeDesktop` → `ClaudeCode`。
- `Codex` → 当 `impersonate_claude_code && protocol == Anthropic` 时为 `ClaudeCode`；否则为 `CodexCli`。
- `Agy` → `Antigravity`（注：`AppType` 无独立 `Gemini` 变体，第三方 `agy` 当前实际探测入口为卡片弹窗）。
- `Copilot` / `None`（未传 `appType` 的兼容调用）→ 按协议回落：`Anthropic` → `ClaudeCode`、`GeminiNative` → `GeminiCli`、`OpenAiResponses` / `OpenAiChat` → `CodexCli`。

`probe_provider_models` 通过 `resolve_provider_probe_client_profile` 读取 `provider.meta.impersonate_claude_code`；`probe_models_for_config` 新增可选参数 `appType`（`trim` 后空串视为 `None`，非空走 `AppType::from_str`）与 `impersonateClaudeCode`（缺省 `false`）。

### 本机 CLI 版本探测、校验与回退
- `resolve_client_identity` 调用 `detect_cli_version_sync`（针对 `"claude"` / `"codex"` / `"agy"`；`"gemini"` 直接使用内置默认值），底层复用带 `CommandDeadline` 的 `run_detected_tool_command_with_timeout`（`--version`、超时 `CLI_VERSION_PROBE_TIMEOUT = 3s`、Windows `CREATE_NO_WINDOW`）与 `commands::extract_version`；`codex` 在命令行无有效结果时补充读取 `codex_config::codex_desktop_cli_versions()` 中经校验的最大版本。
- 版本字符串经 `sanitize_cli_version` 校验（`trim` 后非空、无控制字符、通过 `usable_version` 与 `HeaderValue::from_str`），防 CRLF/控制字符注入。
- 内存缓存 `CLI_VERSION_CACHE` 命中 TTL `10` 分钟（`CLI_VERSION_HIT_TTL`）、未命中/失败 TTL `1` 分钟（`CLI_VERSION_MISS_TTL`）；锁在拉起 `spawn_blocking` 前释放，`JoinError`、未安装、失败或超时均静默回退至内置常量：
  - `DEFAULT_CLAUDE_CODE_VERSION = "2.1.154"`
  - `DEFAULT_CODEX_CLI_VERSION = CODEX_OAUTH_CLIENT_VERSION`（当前 `"0.177.3"`）
  - `DEFAULT_GEMINI_CLI_VERSION = "1.0"`
  - `DEFAULT_AGY_CLI_VERSION = "1.0.0"`
- **Windows + WSL 口径**：本期未改动 `tool_process.rs`，WSL 配置的工具在 `wsl_unc_path_to_linux(&std::env::temp_dir())` 处立即返回 `Err`，零进程开销静默回退内置版本常量。

### 请求头与请求体伪装矩阵
移除原有 `USER_AGENT: "cc-switch"` 兜底；按 `(profile, protocol)` 注入匹配字段，避免跨协议污染：

| 身份 | 始终设置的 `User-Agent` | 协议专属请求头 | 请求体变化 |
| --- | --- | --- | --- |
| `ClaudeCode` | `claude-cli/{version} (external, cli)` | 仅 `Anthropic`：`anthropic-beta: claude-code-20250219`、`x-app: cli`、`accept: application/json`（配合既有 `anthropic-version: 2023-06-01`） | 仅 `Anthropic`：注入首条 `system` 文本块 `CLAUDE_CODE_SYSTEM_IDENTITY` |
| `CodexCli` | `codex_cli_rs/{version} ({os}; {arch})` | 仅 `OpenAiResponses` / `OpenAiChat`：`originator: codex_cli_rs`、`version: {version}` 及单批次共享随机 UUID v4 的 `session_id`、`x-client-request-id`、`x-codex-window-id: {session_id}:0` | 无 |
| `GeminiCli` | `GeminiCLI/{version}` | 仅 `GeminiNative`：`x-goog-api-client: GeminiCLI/{version}` | 无 |
| `Antigravity` | `antigravity/{version} ({os}; {arch})` | 仅 `GeminiNative`：`x-goog-api-client: GeminiCLI/{DEFAULT_GEMINI_CLI_VERSION}` | 无 |

### 覆盖优先级、脱敏与测试隔离
- **请求头优先级**：`默认伪装头 < custom_user_agent < request_headers`（显式配置可覆盖 `User-Agent` 及 `anthropic-beta`、`x-app`、`originator` 等任意同名默认头）。
- **Antigravity 卡片自定义头合并**：`merge_provider_probe_headers` 在 `AppType::Agy` 下将 `row_custom_headers(&provider.settings_config)` 忽略大小写去重覆盖到 `local_proxy_request_overrides.headers` 之上，并一并纳入 `collect_known_secrets` 脱敏。
- **前置快速失败与测试隔离**：`probe_models` 在调用 `resolve_client_identity` 前先执行 `normalize_models`、`validate_probe_headers_input` 与首个 URL 预检；同时提供 `#[cfg(test)] pub(crate) async fn probe_models_with_identity` 供回环异步单测注入固定 `ResolvedClientIdentity`，避免触及 `SETTINGS_STORE`、真实用户目录、`LOCALAPPDATA`、真实 CLI 子进程与 `CLI_VERSION_CACHE`。

### 前端透传
- `src/lib/api/model-probe.ts` 与 `src/components/providers/forms/ProbeModelsPicker.tsx` 增加并透传可选 `appType` 与 `impersonateClaudeCode`（回归单测见 `src/lib/api/model-probe.test.ts`）。
- 调用点补齐：`ClaudeFormFields.tsx`（Stack 与 Classic 两处传 `appType: "claude"`）、`ClaudeDesktopProviderForm.tsx`（传 `appType: "claude-desktop"`，并补齐既有漏传的 `supportsRequestOverrides` 门控 `customUserAgent` / `requestHeaders`）、`CodexFormFields.tsx`（传 `appType: "codex"` 与 `impersonateClaudeCode`）、`GeminiFormFields.tsx`（传 `appType: appId`）。

### 已知范围外缺口与核验口径
- **范围外既有缺口**：`CodexFormFields.tsx` 的 `getProbeConfig` 仍未透传 `apiKeyField: anthropicAuthField`；`codex_config.rs` 的 `codex_desktop_cli_versions()` 按 semver 子目录名匹配，不采集哈希子目录内的 Codex 桌面版二进制，此时静默回退 `0.177.3`。
- **核验口径**：本节仅依据当前源码与 `TaskList/20270102-01-模型测试-客户端请求伪装改造/03_收尾汇报.md` 进行静态核对整理；归档中记录的 `cargo test`、回环捕获及 Vitest 结果未在本轮重新执行，且未执行真实公网付费网关请求、WSL 发行版 CLI 版本读取及桌面 GUI 手工点测，文档状态保持 `draft`。
