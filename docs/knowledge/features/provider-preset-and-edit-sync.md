---
id: "FEATURE-PROVIDER-PRESET-EDIT-SYNC"
title: "供应商预设模型与编辑页按预设同步"
document_type: "feature"
status: "draft"
targets:
  - "ALL"
keywords:
  - "Flexem"
  - "Opus 5.6"
  - "claude-opus-5-6"
  - "gpt-6.3-astra"
  - "presets/manifest.json"
  - "按预设更新"
  - "ApplyPresetToEditDialog"
  - "applyPresetToDraft"
  - "mergeClaudePresetDraft"
  - "mergeCodexPresetDraft"
  - "mergeClaudeDesktopPresetDraft"
  - "预设热更新"
  - "presetRegistry"
  - "useRefreshRemotePresets"
  - "ANTHROPIC_MODEL"
  - "UniversalProvider"
source_files:
  - "presets/manifest.json"
  - "src/config/commonProbeModels.ts"
  - "src/config/copilotProviderPresets.ts"
  - "src-tauri/src/live/project/claude.rs"
  - "src-tauri/src/proxy/thinking_optimizer.rs"
  - "src-tauri/src/database/schema.rs"
  - "src-tauri/src/live/project/agy.rs"
  - "src/config/claudeProviderPresets.ts"
  - "src/config/codexProviderPresets.ts"
  - "src/config/claudeDesktopProviderPresets.ts"
  - "src/config/presetSearchAliases.ts"
  - "src/config/presetSortOrder.ts"
  - "src/components/providers/forms/ApplyPresetToEditDialog.tsx"
  - "src/components/providers/forms/helpers/applyPresetToDraft.ts"
  - "src/components/providers/forms/ProviderForm.tsx"
  - "src/components/providers/forms/ClaudeStackModelsField.tsx"
  - "src/components/providers/forms/ClaudeDesktopProviderForm.tsx"
  - "src/components/universal/UniversalProviderFormModal.tsx"
  - "src-tauri/src/provider.rs"
  - "src-tauri/src/mode/controller.rs"
  - "src/lib/presetRegistry.ts"
  - "src/lib/api/preset-sync.ts"
  - "tests/utils/presetManifestFixture.ts"
  - "vitest.workspace.ts"
entry_symbols:
  - "ApplyPresetToEditDialog"
  - "PresetApplyFields"
  - "DEFAULT_PRESET_APPLY_FIELDS"
  - "mergeClaudePresetDraft"
  - "mergeCodexPresetDraft"
  - "mergeGeminiPresetDraft"
  - "mergeClaudeDesktopPresetDraft"
  - "resolvePresetById"
  - "useEffectiveClaudePresets"
  - "useEffectiveCodexPresets"
  - "useEffectiveClaudeDesktopPresets"
  - "useEffectiveGeminiPresets"
  - "useRefreshRemotePresets"
  - "useEffectivePresetMeta"
  - "PRESET_SEARCH_ALIASES"
  - "PRESET_SORT_WEIGHTS"
  - "syncClaudeConfigFromStackRows"
  - "handleClaudeStackRowsChange"
  - "handlePresetChange"
  - "handleApplyPresetInEdit"
  - "claudeConfigJson"
  - "UniversalProvider::to_claude_provider"
  - "claude_route_projection"
  - "POINT_RELEASE_CLIENT_IDS"
  - "thinking_cannot_be_disabled"
  - "accepts_unsigned_tool_history"
  - "BUILTIN_VENDOR_MODELS"
  - "copilotOfficialPreset"
related_documents:
  - "../CATALOG.md"
  - "./model-connectivity-probe.md"
  - "./preset-manifest-hot-update.md"
  - "./usage-provider-attribution-and-dedup.md"
last_verified: "2026-12-23"
source_revision: "91b03cb81+uncommitted"
verified_by: "project-docs 增量同步（子代理）"
verification_scope: "2026-12-23 仅复核本次 schema.rs 与 Antigravity 代理记账变更对本文的影响（model_pricing 种子未变）；预设与编辑同步其余章节及测试结论沿用 2026-12-22 核对与任务归档，未重跑或实机验证"
invalidated_by:
  - "presets/manifest.json"
  - "src/config/commonProbeModels.ts"
  - "src/config/copilotProviderPresets.ts"
  - "src-tauri/src/live/project/claude.rs"
  - "src-tauri/src/proxy/thinking_optimizer.rs"
  - "src-tauri/src/database/schema.rs"
  - "src-tauri/src/live/project/agy.rs"
  - "src/config/claudeProviderPresets.ts"
  - "src/config/codexProviderPresets.ts"
  - "src/config/claudeDesktopProviderPresets.ts"
  - "src/config/presetSearchAliases.ts"
  - "src/config/presetSortOrder.ts"
  - "src/components/providers/forms/helpers/applyPresetToDraft.ts"
  - "src/lib/presetRegistry.ts"
  - "src/lib/api/preset-sync.ts"
  - "src/components/providers/forms/ProviderForm.tsx"
  - "src/components/providers/forms/ClaudeStackModelsField.tsx"
  - "src/components/universal/UniversalProviderFormModal.tsx"
  - "src-tauri/src/provider.rs"
  - "src-tauri/src/mode/controller.rs"
---

# 供应商预设模型与编辑页按预设同步

## 1. 一句话结论

内置源码（`src/config/*ProviderPresets.ts`）仅保留官方与托管 OAuth 基础预设作为合并基线，不再包含任何 Flexem 预设与 Flexem 模型工厂；全部 7 条 Flexem 预设已迁入热更新清单 `presets/manifest.json` 统一维护与下发（搜索别名与排序权重按预设名保留在内置配置中），并在 Flexem GPT 通道统一移除 `gpt-6.2-astra`、主推 `gpt-6.3-astra`。Claude Code 全部本地自动生成路径（热更新 Flexem 预设、内置 `GitHub Copilot` / `Codex` 预设、卡片模型列表编辑、统一供应商预览与后端生成）均已取消自动写入 `env.ANTHROPIC_MODEL`，对卡片已有 `ANTHROPIC_MODEL` 采取完全不碰（不新增、不改写、不强删）策略，默认模型由模型列表首行或三档配置决定。卡片编辑页提供「从预设更新配置」能力，读取内置基线 + 热更新清单合并后的有效预设，允许用户按字段粒度同步到当前编辑草稿并保留个人凭据，同时支持展示当前清单版本与手动刷新。

## 2. 目标与边界

### 2.1 功能目标
- **内置与热更新预设分层**：`src/config/claudeProviderPresets.ts`、`src/config/codexProviderPresets.ts`、`src/config/claudeDesktopProviderPresets.ts` 仅保留官方与 OAuth 预设（其中内置 Claude Code `GitHub Copilot` 与 `Codex` 预设均已移除 `env.ANTHROPIC_MODEL`，完整保留三档 `ANTHROPIC_DEFAULT_{HAIKU,SONNET,OPUS}_MODEL` 与 Codex 272K 窗口配置）；全部 7 条 Flexem 预设（Claude Code 2 条、Codex 2 条、Claude Desktop 3 条）统一由 `presets/manifest.json` 提供并在同步后按既定相对顺序追加到各应用列表末尾。
- **Flexem 预设模型收口（已移除 `gpt-6.2-astra` 与 `gemini-3.8-flash`）**：
  - Claude Code `Flexem-GPT`：`stackModels` 依次为 `gpt-6.3-astra`、`gpt-6.2-sol`、`gpt-6-luna`，默认模型为列表首行 `gpt-6.3-astra[1m]`（清单 `2026.12.17.1` 起预设 `env` 不再声明 `ANTHROPIC_MODEL`）；`Flexem-Claude/Gemini/DS` 现有 10 模型（无 `gemini-3.8-flash`），`env` 同样不再声明 `ANTHROPIC_MODEL`，三档 `ANTHROPIC_DEFAULT_*_MODEL` 在清单 `2026.12.22.1` 中已由 `claude-opus-5-5[1m]` 替换为 `claude-opus-5-6[1m]`。
  - Codex `Flexem-GPT/Gemini/DS(codex)`：`modelCatalog` 移除 `gpt-6.2-astra` 并新增 Helium 后为 10 项，默认 `model = "gpt-6-astra"` 不变；`Flexem-Claude` 保留 3 个 Claude 模型。
  - Claude Desktop `Flexem-GPT`：4 条角色路由映射 3 个 GPT 模型（`claude-opus-5 → gpt-6.3-astra`、`claude-fable-5` / `claude-sonnet-5 → gpt-6.2-sol`、`claude-haiku-4-5 → gpt-6-luna`，已删除冗余 `claude-opus-5-r2`）；`Flexem-Claude` 保留直连 3 条同名路由，`Flexem-Claude/Gemini/DS` 现有 10 条路由（无 `claude-opus-5-r6`）。
- 在卡片编辑模式提供 `ApplyPresetToEditDialog`，支持选择非官方、非 OAuth 的有效预设条目，并逐项勾选要覆盖的字段组。
- 编辑页弹窗展示当前生效预设版本并提供「刷新预设」入口；可选项来自内置基线 + 远端增量合并后的有效预设，搜索同步匹配 `PRESET_SEARCH_ALIASES` 与热更新别名。

### 2.2 非目标（不负责内容）
- 不在新建模式改变原有 `ProviderPresetSelector` 的行为。
- 不静默覆盖用户的 API Key、备注、用量查询脚本与自定义请求头。
- 不在点击「应用预设」时直接落盘数据库或 Live 配置，仅更新表单草稿，由用户确认后点击保存生效；也不自动改写用户已保存的旧卡片。
- 不处理预制供应商模型列表之外的 `gpt-6.2-astra` 引用（如 `src/config/commonProbeModels.ts` 探针候选、`src-tauri/src/database/schema.rs` 模型定价、`src-tauri/src/proxy/providers/transform_responses.rs`、`src-tauri/src/services/codex_oauth_models.rs` 等仍保留）。
- 不负责远端清单的拉取、安全校验、版本仲裁与缓存维护；这些由「预设清单热更新」链路负责，见 [preset-manifest-hot-update.md](./preset-manifest-hot-update.md)。

## 3. 适用范围与合并字段契约

| 字段组（`PresetApplyFields`） | 默认勾选 | 覆盖内容（以 `mergeClaudePresetDraft` 等纯函数为准） | 保留内容 | 验证状态 |
|---|---|---|---|---|
| `models` | 是 | 模型列表（如 `stackModels` / `modelCatalog` / `modelRoutes`）、默认模型环境变量与思考档位 | API Key、备注、用量脚本、自定义请求头 | 仅静态核对 |
| `endpoint` | 是 | API 端点 URL、上游协议格式（`apiFormat`）、`isFullUrl` 开关与鉴权字段名（`apiKeyField`） | API Key 等鉴权凭据值本身 | 仅静态核对 |
| `identity` | 是 | 官网链接（`websiteUrl`）、图标（`icon`）与图标配色（`iconColor`） | — | 仅静态核对 |
| `name` | 否 | 卡片显示名称 | — | 仅静态核对 |

## 4. 端到端执行链路

1. **入口呈现**：`ProviderForm`（与 `ClaudeDesktopProviderForm`）在编辑态且存在可选非官方/非 OAuth 预设时，渲染 `ApplyPresetToEditDialog`；表单与弹窗通过 `useEffectiveClaudePresets` / `useEffectiveCodexPresets` / `useEffectiveGeminiPresets` / `useEffectiveClaudeDesktopPresets` 消费当前有效预设快照（其中 7 条 Flexem 预设在热更新清单生效后由 `mergeAppPresets` 按迁移前相对顺序追加到各应用末尾）。
2. **版本展示与刷新**：`ApplyPresetToEditDialog` 读取 `useEffectivePresetMeta` 展示当前预设版本，并可通过 `useRefreshRemotePresets` 拉取最新增量；预设回查统一经 `resolvePresetById` 兼容稳定名称键（`<prefix>:<name>`）与旧下标 ID（`<prefix>-<index>`）。
3. **预设筛选与勾选**：`ApplyPresetToEditDialog` 通过 `isSelectablePreset` 过滤官方及 OAuth 预设，默认使用 `DEFAULT_PRESET_APPLY_FIELDS`（勾选 `models`、`endpoint`、`identity`，不勾选 `name`）；搜索同时匹配预设显示名、内部名称与热更新 `searchAliases`。
4. **纯函数草稿合并与模型列表同步**：用户确认后，调用 `src/components/providers/forms/helpers/applyPresetToDraft.ts` 中对应的草稿合并函数（`mergeClaudePresetDraft` / `mergeCodexPresetDraft` / `mergeGeminiPresetDraft` / `mergeClaudeDesktopPresetDraft`），生成新快照并回填表单草稿状态。Claude Code 勾选 `models` 字段组时由 `handleApplyPresetInEdit` 调用 `syncClaudeConfigFromStackRows` 重建 `modelPicker` / `modelSettings`（新建卡片选择预设的 `handlePresetChange` 与用户手动编辑模型列表的 `handleClaudeStackRowsChange` 均复用该函数）。`syncClaudeConfigFromStackRows` 仅同步 `modelPicker` 与 `modelSettings.<id>.autoCompactWindow`，完全不读写 `parsed.env`，因此预设应用与任意模型列表编辑均不再自动写入或改写 `env.ANTHROPIC_MODEL`；模型列表帮助文案（`ClaudeStackModelsField.tsx` 与 `src/i18n/locales/zh.json` 中的 `providerForm.stackModelDefaultHelp`）同步说明第一行为默认模型，不再提及写入 `ANTHROPIC_MODEL`。
5. **手动保存落盘**：用户继续检查或微调后点击表单保存按钮才写入数据库。

## 5. 异常路径与关键约束

- **官方与 OAuth 预设隔离**：`isSelectablePreset` 排除 `category === "official"`、`isOfficial`、`requiresOAuth` 及 `github_copilot` / `codex_oauth` 类型预设；若无可用预设则组件不渲染。由于内置静态基线仅保留官方与托管 OAuth 预设，首次安装且完全离线、本地无缓存时，可选预设列表为空（不显示 Flexem 预设及编辑页按预设更新横幅），成功同步清单后恢复。
- **凭据不丢失不变量**：合并函数在克隆 `settingsConfig` / `auth` 后仅按勾选字段覆盖目标键，原有 API Key、备注与本地代理自定义请求头必须保持不变。
- **预设来源边界**：弹窗只消费有效预设快照，不直接读取或写入远端清单缓存；远端增量是否生效由 `preset-manifest-hot-update.md` 描述的安全校验与版本仲裁决定。
- **`ANTHROPIC_MODEL` 不自动写入与“完全不碰”契约**：
  - 全部本地自动生成路径均不再写入 `env.ANTHROPIC_MODEL`：热更新 Flexem 预设、内置 `GitHub Copilot` / `Codex` 预设、卡片表单模型列表编辑（`syncClaudeConfigFromStackRows`），以及统一供应商前端预览（`UniversalProviderFormModal.tsx` 的 `claudeConfigJson`）与后端生成（`src-tauri/src/provider.rs` 的 `UniversalProvider::to_claude_provider`）。
  - 统一供应商两端对 `model`、`haiku_model`、`sonnet_model`、`opus_model` 均先做去空白过滤，为空时三档回落到主模型（主模型为空时回落到 `"claude-sonnet-4-20250514"`），前后端严格一致且仅输出三档 `ANTHROPIC_DEFAULT_{HAIKU,SONNET,OPUS}_MODEL`。
  - 卡片原本不含 `ANTHROPIC_MODEL` 时绝不注入；旧卡片或用户手写已有 `ANTHROPIC_MODEL` 时，编辑模型列表或统一供应商同步均原样保留、既不改写也不强删。仅保留用户在 JSON 编辑器手写及外部 Deeplink 显式携带 `model` 参数的场景，且前后端对已有 `ANTHROPIC_MODEL` 的读取、映射与热清理兼容保持不变。
- **路由模式投影**：`src-tauri/src/mode/controller.rs` 的 `claude_route_projection` 在卡片带多模型配置（`meta.stackModels` 或 `modelPicker.options`）时，通过 `env_string(&route_projection.env, "ANTHROPIC_MODEL")` 判断：仅当路由卡片原 `env` 显式包含非空 `ANTHROPIC_MODEL` 时**原样透传**（不自动注入，也不再按列表首行 `models.default_model` 覆写）；卡片缺失该键或为空白串 `""` 时不向 live `settings.json` 写入并清除遗留旧值。四档别名 `ANTHROPIC_DEFAULT_{HAIKU,SONNET,OPUS,FABLE}_MODEL`（及 `_NAME`）仍指向列表首行。

## 6. 验证方法与待确认项

### 6.1 验证方法
- 运行全量前端检查与单测：`pnpm typecheck`、`pnpm test:unit`
- 预设规范与迁移回归：
  - `tests/config/flexemPresets.test.ts`：通过 `tests/utils/presetManifestFixture.ts`（`installRepoPresetManifest()` / `REPO_PRESET_MANIFEST`）注入仓库清单后，验证内置数组无 Flexem、清单合并后 7 条顺序与模型/路由、无 `gpt-6.2-astra` 与 `gemini-3.8-flash`。
  - `tests/config/claudeProviderPresets.test.ts`：验证 Claude Code 内置静态数组仅保留 3 条官方/OAuth 预设、不含 Flexem，且 `GitHub Copilot` 与 `Codex` 预设不含 `env.ANTHROPIC_MODEL`、三档默认模型与 Codex 272K 窗口配置完整。
  - `tests/config/presetModelMetadata.test.ts`：因写入 `presetRegistry` 外部 store，在 `vitest.workspace.ts` 中运行于 `NODE_ISOLATED_INCLUDE`，注入仓库清单后校验 `ag.fbox360.com` 1.05M 窗口豁免。
  - `tests/components/ProviderForm.flexemPresets.test.tsx`、`tests/components/ClaudeDesktopProviderForm.test.tsx`、`tests/components/applyPresetToDraft.test.ts`、`tests/components/PresetHotUpdate.integration.test.tsx`：注入清单后分别验证预设表单接线、Desktop 路由行数（`Flexem-GPT` 为 4 条、`Flexem-Claude/Gemini/DS` 为 9 条）、草稿合并与编辑页应用预设时的 API Key 保留；其中 `ProviderForm.flexemPresets.test.tsx`、`applyPresetToDraft.test.ts`、`PresetHotUpdate.integration.test.tsx` 还断言新建卡片与编辑页应用 Flexem Claude Code 预设后 `env` 不含 `ANTHROPIC_MODEL`。
  - `tests/components/ProviderForm.stackModels.test.tsx` 与 `tests/components/ProviderForm.claudeCopilot.test.tsx`：验证编辑模型列表同步 `meta.stackModels` / `modelPicker` / `modelSettings` 时，原无 `ANTHROPIC_MODEL` 永不写入，已有 `ANTHROPIC_MODEL` 保持原值不变。
  - `tests/components/UniversalProviderFormModal.test.tsx` 与 `cargo test --manifest-path src-tauri/Cargo.toml universal_provider_to_claude_provider`：验证统一供应商前后端 Claude 配置均不含 `ANTHROPIC_MODEL`，且全填/空串/空白串/`None` 回落严格一致。
- 清单校验：`tests/config/presetManifest.test.ts` 与后端 `cargo test --manifest-path src-tauri/Cargo.toml repository_manifest_passes_validation`。
- 路由模式投影：`cargo test --manifest-path src-tauri/Cargo.toml mode::controller::mode_tests`，其中 `routing_mode_omits_anthropic_model_when_route_card_omits_it` 与 `routing_mode_preserves_explicit_anthropic_model_and_skips_blank` 分别覆盖卡片不含/为空串时不注入并清理遗留旧值、卡片显式配置非空 `ANTHROPIC_MODEL` 时原样透传不被首行覆写，同时四档别名与 `modelPicker` 照常生成。

### 6.2 待确认项与残余风险
- 本文档本次仅完成静态源码与配置核对，未在本轮文档维护会话内直接重跑上述前端/Rust 测试或实机拉取远端清单。
- 预设列表现为内置基线 + 远端增量合并结果；全新离线客户端在首次拉取清单前无 Flexem 预设，已安装旧客户端若保留旧缓存（如 `2026.12.13.2`），将在后台检查（最长约 20 秒）或手动刷新升级至 `2026.12.22.1` 前短暂保留旧预设条目。
- `ANTHROPIC_MODEL` 全自动路径取消写入改造：单测、类型检查、全量 `cargo test` 及组件/隔离文件系统效果验证结论见任务归档 `TaskList/20261221-01-Claude取消自动写入ANTHROPIC_MODEL改造/03_收尾汇报.md`（历史前置改造见 `TaskList/20261217-01-预制供应商热更新ANTHROPIC_MODEL删除改造/03_收尾汇报.md`）；未执行打包后 Tauri 桌面 GUI 实机点击验收与真实上游联网 `/v1/models` 拉取验证，且数据库中已保存的旧卡片不会自动迁移（旧卡片原有 `ANTHROPIC_MODEL` 需由用户按需在 JSON 编辑器删除或通过「从预设更新配置」覆盖）。

## 2026-12-19 增量：Helium 与清单顺序

- 清单 `2026.12.19.1` 在 Claude Code、Codex、Claude Desktop 三张混合卡各新增 `gemini-helium`，Desktop 新路由为 `claude-opus-5-r8`，既有路由和 TOML 默认保持不变。
- 清单按系列分组，组内按复杂任务定位从强到弱排列。Claude Code 混合卡保留 `claude-opus-5-5[1m]` 首位。清单发布后，刷新预设即可用于新建卡片。已有卡片须主动从预设更新，用户自定义列表不会自动重排。该顺序未经跨模型基准测试。
- `src-tauri/src/live/project/agy.rs` 的 `gemini_4_model_options` 与 `src/utils/deepLinkConfigPreview.ts` 对齐 Helium 图像能力、1048576 上下文及 65536 输出；路由默认展开 low/medium/high/xhigh 四档，显式选项优先，直连保持裸 ID。
- `transform_gemini.rs`、`transform_codex_gemini.rs` 支持 Helium 五档推理，minimal/关闭思考映射最低档；未指定保持上游默认，不将路由四档等同于原生能力。
- `src-tauri/src/database/schema.rs` 种子价按百万 token：输入 1.50、输出 7.50、缓存读 0.075 美元，缓存写 0。`src-tauri/src/services/usage_stats.rs` 对已知 tiered/effort 后缀回退基础价并统计归组，精确自定义价格优先，未知后缀不误命中。这是本地估算契约，不保证中转实际收费或开通。

本节依据当前源码差异与 `TaskList/20261219-02-CLI副本与模型预设改造/03_收尾汇报.md` 增量维护；本次未重跑测试或构建，归档测试结果不代表真实升级或模型 API 实测，状态保持 `draft`。

## 2026-12-22 增量：Opus 5.6 全功能支持与 Antigravity 边界变更

- **预设清单替换（`2026.12.22.1`）**：`presets/manifest.json` 递增至 `manifestVersion = "2026.12.22.1"`、`updatedAt = "2026-12-22T00:00:00Z"`；4 条 Flexem 预设（Claude Code `Flexem-Claude/Gemini/DS`、Codex `Flexem-Claude`、Claude Desktop `Flexem-Claude` 与 `Flexem-Claude/Gemini/DS`）中的 `claude-opus-5-5` 直接替换为 `claude-opus-5-6`（保留 `[1m]`、顺序、窗口、模态、思考档位及不写 `ANTHROPIC_MODEL`）。
- **通用能力新增并保留 `claude-opus-5-5` 兼容**：
  - `src/config/commonProbeModels.ts`：`BUILTIN_VENDOR_MODELS.claude` 首位新增 `"claude-opus-5-6"`。
  - `src/config/copilotProviderPresets.ts`：`copilotOfficialPreset.models` 新增 `"claude-opus-5.6"`（保留 `"claude-opus-5.5"`）。
  - `src-tauri/src/live/project/claude.rs`：`POINT_RELEASE_CLIENT_IDS` 在 `"opus-5"/"5"` 前插入 `(PROXY_OPUS_ALIAS, "opus-5", "6", "claude-opus-5-6")`；`src-tauri/src/claude_desktop_config.rs` 补充对应路由发布回归单测。
  - `src-tauri/src/proxy/thinking_optimizer.rs`：`thinking_cannot_be_disabled` 与 `accepts_unsigned_tool_history` 新增 `"opus-5-6"`（保留 `"opus-5-5"`）。
  - `src-tauri/src/database/schema.rs`：`model_pricing` 种子表新增 `("claude-opus-5-6", "Claude Opus 5.6", "4", "20", "0.20", "5")`（与 Opus 5.5 同价位；老库通过 `INSERT OR IGNORE` 补齐，保留历史 `claude-opus-5-5`）。
- **Antigravity 直连保真与代理转换**：直连取消 `DIRECT_EFFORT_MODELS` 强加后缀、保留 `models.list[]` 扩展字段与 OpenAI `/v1` 路径；代理模式新增可选 `gateway.upstreamApiFormat`（`"passthrough"` / `"openai_responses"`）并支持 Chat Completions ↔ Responses 双向转换。详见 [../../agy-route-stack-design-zh.md](../../agy-route-stack-design-zh.md) 文末增量说明及 [./model-connectivity-probe.md](./model-connectivity-probe.md)。（2026-12-23 增量复核：`src-tauri/src/database/schema.rs` 新增 `provider_switch_history` 表不涉及本文 `model_pricing` 种子；Antigravity OpenAI / Responses 代理请求现已补齐流式与非流式实时记账及 `TOTAL` vs `FRESH` 跨源去重，详见 [./usage-provider-attribution-and-dedup.md](./usage-provider-attribution-and-dedup.md)。）
- **已知上游行为提示**（引自任务归档）：实测 `https://ag.fbox360.com/v1/code/completion/v1/messages` 调用 `claude-opus-5-6` 返回 HTTP 200 但响应体回显模型名为 `claude-sonnet-5-5`（属上游映射策略）；`gemini-helium` 在该中转站返回 HTTP 400（无权访问/未知模型）。

本节依据当前源码差异与 `TaskList/20261222-01-Opus5.6与Antigravity代理改造/03_收尾汇报.md` 增量维护；本次未重跑测试或构建，改动后未进行真实线上中转联调或 Tauri 桌面 GUI 实机验收，状态保持 `draft`。
