---
id: "FEATURE-PROVIDER-PRESET-EDIT-SYNC"
title: "供应商预设模型与编辑页按预设同步"
document_type: "feature"
status: "draft"
targets:
  - "ALL"
keywords:
  - "Flexem"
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
source_files:
  - "presets/manifest.json"
  - "src/config/claudeProviderPresets.ts"
  - "src/config/codexProviderPresets.ts"
  - "src/config/claudeDesktopProviderPresets.ts"
  - "src/config/presetSearchAliases.ts"
  - "src/config/presetSortOrder.ts"
  - "src/components/providers/forms/ApplyPresetToEditDialog.tsx"
  - "src/components/providers/forms/helpers/applyPresetToDraft.ts"
  - "src/components/providers/forms/ProviderForm.tsx"
  - "src/components/providers/forms/ClaudeDesktopProviderForm.tsx"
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
  - "claude_route_projection"
related_documents:
  - "../CATALOG.md"
  - "./model-connectivity-probe.md"
  - "./preset-manifest-hot-update.md"
last_verified: "2026-12-19"
source_revision: "unavailable"
verified_by: "project-docs 增量同步（主代理）"
verification_scope: "2026-12-19 仅增量静态核对；测试结论引用任务归档，未重跑或进行实机验证"
invalidated_by:
  - "presets/manifest.json"
  - "src/config/claudeProviderPresets.ts"
  - "src/config/codexProviderPresets.ts"
  - "src/config/claudeDesktopProviderPresets.ts"
  - "src/config/presetSearchAliases.ts"
  - "src/config/presetSortOrder.ts"
  - "src/components/providers/forms/helpers/applyPresetToDraft.ts"
  - "src/lib/presetRegistry.ts"
  - "src/lib/api/preset-sync.ts"
  - "src/components/providers/forms/ProviderForm.tsx"
  - "src-tauri/src/mode/controller.rs"
---

# 供应商预设模型与编辑页按预设同步

## 1. 一句话结论

内置源码（`src/config/*ProviderPresets.ts`）仅保留官方与托管 OAuth 基础预设作为合并基线，不再包含任何 Flexem 预设与 Flexem 模型工厂；全部 7 条 Flexem 预设已迁入热更新清单 `presets/manifest.json` 统一维护与下发（搜索别名与排序权重按预设名保留在内置配置中），并在 Flexem GPT 通道统一移除 `gpt-6.2-astra`、主推 `gpt-6.3-astra`；两条 Claude Code Flexem 预设自清单 `2026.12.17.1` 起不再声明 `env.ANTHROPIC_MODEL`，默认模型只由模型列表首行决定。卡片编辑页提供「从预设更新配置」能力，读取内置基线 + 热更新清单合并后的有效预设，允许用户按字段粒度同步到当前编辑草稿并保留个人凭据，同时支持展示当前清单版本与手动刷新。

## 2. 目标与边界

### 2.1 功能目标
- **内置与热更新预设分层**：`src/config/claudeProviderPresets.ts`、`src/config/codexProviderPresets.ts`、`src/config/claudeDesktopProviderPresets.ts` 仅保留官方与 OAuth 预设；全部 7 条 Flexem 预设（Claude Code 2 条、Codex 2 条、Claude Desktop 3 条）统一由 `presets/manifest.json` 提供并在同步后按既定相对顺序追加到各应用列表末尾。
- **Flexem 预设模型收口（已移除 `gpt-6.2-astra` 与 `gemini-3.8-flash`）**：
  - Claude Code `Flexem-GPT`：`stackModels` 依次为 `gpt-6.3-astra`、`gpt-6.2-sol`、`gpt-6-luna`，默认模型为列表首行 `gpt-6.3-astra[1m]`（清单 `2026.12.17.1` 起预设 `env` 不再声明 `ANTHROPIC_MODEL`）；`Flexem-Claude/Gemini/DS` 现有 10 模型（无 `gemini-3.8-flash`），`env` 同样不再声明 `ANTHROPIC_MODEL`，三档 `ANTHROPIC_DEFAULT_*_MODEL` 仍为 `claude-opus-5-5[1m]`。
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
4. **纯函数草稿合并**：用户确认后，调用 `src/components/providers/forms/helpers/applyPresetToDraft.ts` 中对应的草稿合并函数（`mergeClaudePresetDraft` / `mergeCodexPresetDraft` / `mergeGeminiPresetDraft` / `mergeClaudeDesktopPresetDraft`），生成新快照并回填表单草稿状态。Claude Code 在勾选 `models` 字段组时随后调用 `syncClaudeConfigFromStackRows(…, omitAnthropicModel = true)` 重建 `modelPicker` / `modelSettings`，不再把列表首行写回 `env.ANTHROPIC_MODEL`（新建卡片选择预设的 `handleSelectPreset` 同理；仅用户手动编辑模型列表时仍写回）。
5. **手动保存落盘**：用户继续检查或微调后点击表单保存按钮才写入数据库。

## 5. 异常路径与关键约束

- **官方与 OAuth 预设隔离**：`isSelectablePreset` 排除 `category === "official"`、`isOfficial`、`requiresOAuth` 及 `github_copilot` / `codex_oauth` 类型预设；若无可用预设则组件不渲染。由于内置静态基线仅保留官方与托管 OAuth 预设，首次安装且完全离线、本地无缓存时，可选预设列表为空（不显示 Flexem 预设及编辑页按预设更新横幅），成功同步清单后恢复。
- **凭据不丢失不变量**：合并函数在克隆 `settingsConfig` / `auth` 后仅按勾选字段覆盖目标键，原有 API Key、备注与本地代理自定义请求头必须保持不变。
- **预设来源边界**：弹窗只消费有效预设快照，不直接读取或写入远端清单缓存；远端增量是否生效由 `preset-manifest-hot-update.md` 描述的安全校验与版本仲裁决定。
- **路由模式投影**：`src-tauri/src/mode/controller.rs` 的 `claude_route_projection` 在卡片带多模型配置（`meta.stackModels` 或 `modelPicker.options`）时，仅当路由卡片自身 `env` 含 `ANTHROPIC_MODEL` 才向 Claude Code `settings.json` 写入该键（值为列表首行模型）；四档别名 `ANTHROPIC_DEFAULT_{HAIKU,SONNET,OPUS,FABLE}_MODEL`（及 `_NAME`）仍指向列表首行。因此新建或应用预设后的 Flexem 卡片在路由模式下不再投影 `ANTHROPIC_MODEL`；已保存且自带该键的旧卡片行为不变。

## 6. 验证方法与待确认项

### 6.1 验证方法
- 运行全量前端检查与单测：`pnpm typecheck`、`pnpm test:unit`
- 预设规范与迁移回归：
  - `tests/config/flexemPresets.test.ts`：通过 `tests/utils/presetManifestFixture.ts`（`installRepoPresetManifest()` / `REPO_PRESET_MANIFEST`）注入仓库清单后，验证内置数组无 Flexem、清单合并后 7 条顺序与模型/路由、无 `gpt-6.2-astra` 与 `gemini-3.8-flash`。
  - `tests/config/claudeProviderPresets.test.ts`：验证 Claude Code 内置静态数组仅保留 3 条官方/OAuth 预设且不含 Flexem。
  - `tests/config/presetModelMetadata.test.ts`：因写入 `presetRegistry` 外部 store，在 `vitest.workspace.ts` 中运行于 `NODE_ISOLATED_INCLUDE`，注入仓库清单后校验 `ag.fbox360.com` 1.05M 窗口豁免。
  - `tests/components/ProviderForm.flexemPresets.test.tsx`、`tests/components/ClaudeDesktopProviderForm.test.tsx`、`tests/components/applyPresetToDraft.test.ts`、`tests/components/PresetHotUpdate.integration.test.tsx`：注入清单后分别验证预设表单接线、Desktop 路由行数（`Flexem-GPT` 为 4 条、`Flexem-Claude/Gemini/DS` 为 9 条）、草稿合并与编辑页应用预设时的 API Key 保留；其中 `ProviderForm.flexemPresets.test.tsx`、`applyPresetToDraft.test.ts`、`PresetHotUpdate.integration.test.tsx` 还断言新建卡片与编辑页应用 Flexem Claude Code 预设后 `env` 不含 `ANTHROPIC_MODEL`。
- 清单校验：`tests/config/presetManifest.test.ts` 与后端 `cargo test --manifest-path src-tauri/Cargo.toml repository_manifest_passes_validation`。
- 路由模式投影：`cargo test --manifest-path src-tauri/Cargo.toml mode::controller::mode_tests`，其中 `routing_mode_omits_anthropic_model_when_route_card_omits_it` 覆盖卡片 `env` 不含 `ANTHROPIC_MODEL` 时投影不注入该键、四档别名与 `modelPicker` 照常生成。

### 6.2 待确认项与残余风险
- 本文档本次仅完成静态源码与配置核对，未在本轮文档维护会话内直接重跑上述前端/Rust 测试或实机拉取远端清单。
- 预设列表现为内置基线 + 远端增量合并结果；全新离线客户端在首次拉取清单前无 Flexem 预设，已安装旧客户端若保留旧缓存（如 `2026.12.13.2`），将在后台检查（最长约 20 秒）或手动刷新升级至 `2026.12.19.1` 前短暂保留旧预设条目。
- v4.0.63 的 `ANTHROPIC_MODEL` 删除改造：单测、类型检查与全量 `cargo test` 结果见任务归档 `TaskList/20261217-01-预制供应商热更新ANTHROPIC_MODEL删除改造/03_收尾汇报.md`；安装新版后卡片 JSON 与路由模式 `settings.json` 均不含该键的实机验证尚未执行。

## 2026-12-19 增量：Helium 与清单顺序

- 清单 `2026.12.19.1` 在 Claude Code、Codex、Claude Desktop 三张混合卡各新增 `gemini-helium`，Desktop 新路由为 `claude-opus-5-r8`，既有路由和 TOML 默认保持不变。
- 清单按系列分组，组内按复杂任务定位从强到弱排列。Claude Code 混合卡保留 `claude-opus-5-5[1m]` 首位。清单发布后，刷新预设即可用于新建卡片。已有卡片须主动从预设更新，用户自定义列表不会自动重排。该顺序未经跨模型基准测试。
- `src-tauri/src/live/project/agy.rs` 的 `gemini_4_model_options` 与 `src/utils/deepLinkConfigPreview.ts` 对齐 Helium 图像能力、1048576 上下文及 65536 输出；路由默认展开 low/medium/high/xhigh 四档，显式选项优先，直连保持裸 ID。
- `transform_gemini.rs`、`transform_codex_gemini.rs` 支持 Helium 五档推理，minimal/关闭思考映射最低档；未指定保持上游默认，不将路由四档等同于原生能力。
- `src-tauri/src/database/schema.rs` 种子价按百万 token：输入 1.50、输出 7.50、缓存读 0.075 美元，缓存写 0。`src-tauri/src/services/usage_stats.rs` 对已知 tiered/effort 后缀回退基础价并统计归组，精确自定义价格优先，未知后缀不误命中。这是本地估算契约，不保证中转实际收费或开通。

本节依据当前源码差异与 `TaskList/20261219-02-CLI副本与模型预设改造/03_收尾汇报.md` 增量维护；本次未重跑测试或构建，归档测试结果不代表真实升级或模型 API 实测，状态保持 `draft`。
