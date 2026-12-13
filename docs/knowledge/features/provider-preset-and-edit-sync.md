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
  - "按预设更新"
  - "ApplyPresetToEditDialog"
  - "applyPresetToDraft"
  - "mergeClaudePresetDraft"
  - "预设热更新"
  - "presetRegistry"
  - "useRefreshRemotePresets"
source_files:
  - "src/config/claudeProviderPresets.ts"
  - "src/config/codexProviderPresets.ts"
  - "src/config/claudeDesktopProviderPresets.ts"
  - "src/components/providers/forms/ApplyPresetToEditDialog.tsx"
  - "src/components/providers/forms/helpers/applyPresetToDraft.ts"
  - "src/components/providers/forms/ProviderForm.tsx"
  - "src/components/providers/forms/ClaudeDesktopProviderForm.tsx"
  - "src/lib/presetRegistry.ts"
  - "src/lib/api/preset-sync.ts"
entry_symbols:
  - "ApplyPresetToEditDialog"
  - "PresetApplyFields"
  - "DEFAULT_PRESET_APPLY_FIELDS"
  - "mergeClaudePresetDraft"
  - "resolvePresetById"
  - "useRefreshRemotePresets"
  - "useEffectivePresetMeta"
related_documents:
  - "../CATALOG.md"
  - "./model-connectivity-probe.md"
  - "./preset-manifest-hot-update.md"
last_verified: "2026-12-13"
source_revision: "unavailable"
verified_by: "project-docs 后台增量同步"
verification_scope: "仅静态源码核对"
invalidated_by:
  - "src/config/claudeProviderPresets.ts"
  - "src/config/codexProviderPresets.ts"
  - "src/config/claudeDesktopProviderPresets.ts"
  - "src/components/providers/forms/helpers/applyPresetToDraft.ts"
  - "src/lib/presetRegistry.ts"
  - "src/lib/api/preset-sync.ts"
---

# 供应商预设模型与编辑页按预设同步

## 1. 一句话结论

统一管理 Claude Code、Codex 与 Claude Desktop 的供应商预设（含 Flexem GPT 预设中的 `gpt-6.3-astra`），并在卡片编辑页提供「从预设更新配置」能力，允许用户按字段粒度将最新预设同步到当前编辑草稿而保留个人凭据。静态预设现作为「预设清单热更新」的内置基线，编辑页弹窗读取内置基线 + 远端增量合并后的有效预设，并可展示版本、手动刷新。

## 2. 目标与边界

### 2.1 功能目标
- 在 Claude Code、Codex、Claude Desktop 三应用的 Flexem GPT 预设中收录 `gpt-6.3-astra`，同时保持现有默认模型不变。
- 在卡片编辑模式提供 `ApplyPresetToEditDialog`，支持选择非官方、非 OAuth 的预设条目，并逐项勾选要覆盖的字段组。
- 编辑页弹窗展示当前生效预设版本并提供「刷新预设」入口；可选项来自内置基线 + 远端增量合并后的有效预设，搜索同步匹配热更新别名。

### 2.2 非目标（不负责内容）
- 不在新建模式改变原有 `ProviderPresetSelector` 的行为。
- 不静默覆盖用户的 API Key、备注、用量查询脚本与自定义请求头。
- 不在点击「应用预设」时直接落盘数据库或 Live 配置，仅更新表单草稿，由用户确认后点击保存生效。
- 不负责远端清单的拉取、安全校验、版本仲裁与缓存维护；这些由「预设清单热更新」链路负责，见 [preset-manifest-hot-update.md](./preset-manifest-hot-update.md)。

## 3. 适用范围与合并字段契约

| 字段组（`PresetApplyFields`） | 默认勾选 | 覆盖内容（以 `mergeClaudePresetDraft` 等纯函数为准） | 保留内容 | 验证状态 |
|---|---|---|---|---|
| `models` | 是 | 模型列表（如 `stackModels` / `modelCatalog` / `modelRoutes`）、默认模型环境变量与思考档位 | API Key、备注、用量脚本、自定义请求头 | 仅静态核对 |
| `endpoint` | 是 | API 端点 URL、上游协议格式（`apiFormat`）、`isFullUrl` 开关与鉴权字段名（`apiKeyField`） | API Key 等鉴权凭据值本身 | 仅静态核对 |
| `identity` | 是 | 官网链接（`websiteUrl`）、图标（`icon`）与图标配色（`iconColor`） | — | 仅静态核对 |
| `name` | 否 | 卡片显示名称 | — | 仅静态核对 |

## 4. 端到端执行链路

1. **入口呈现**：`ProviderForm`（与 `ClaudeDesktopProviderForm`）在编辑态且存在可选非官方/非 OAuth 预设时，渲染 `ApplyPresetToEditDialog`；表单与弹窗通过 `useEffective*Presets` 消费当前有效预设快照。
2. **版本展示与刷新**：`ApplyPresetToEditDialog` 读取 `useEffectivePresetMeta` 展示当前预设版本，并可通过 `useRefreshRemotePresets` 拉取最新增量；预设回查统一经 `resolvePresetById` 兼容稳定名称键与旧下标 ID。
3. **预设筛选与勾选**：`ApplyPresetToEditDialog` 通过 `isSelectablePreset` 过滤官方及 OAuth 预设，默认使用 `DEFAULT_PRESET_APPLY_FIELDS`（勾选 `models`、`endpoint`、`identity`，不勾选 `name`）；搜索同时匹配预设显示名、内部名称与热更新 `searchAliases`。
4. **纯函数草稿合并**：用户确认后，调用 `src/components/providers/forms/helpers/applyPresetToDraft.ts` 中对应的草稿合并函数，生成新快照并回填表单草稿状态。
5. **手动保存落盘**：用户继续检查或微调后点击表单保存按钮才写入数据库。

## 5. 异常路径与关键约束

- **官方与 OAuth 预设隔离**：`isSelectablePreset` 排除 `category === "official"`、`isOfficial`、`requiresOAuth` 及 `github_copilot` / `codex_oauth` 类型预设；若无可用预设则组件不渲染。
- **凭据不丢失不变量**：合并函数在克隆 `settingsConfig` 后仅按勾选字段覆盖目标键，原有 API Key、备注与本地代理自定义请求头必须保持不变。
- **预设来源边界**：弹窗只消费有效预设快照，不直接读取或写入远端清单缓存；远端增量是否生效由 `preset-manifest-hot-update.md` 描述的安全校验与版本仲裁决定。

## 6. 验证方法与待确认项

### 6.1 验证方法
- 运行预设规范与合并逻辑相关单元测试：`pnpm test:unit`
- 运行 TypeScript 类型检查：`pnpm typecheck`
- 热更新联动回归：`tests/components/PresetHotUpdate.integration.test.tsx`（编辑弹窗应用新预设后保留 API Key）

### 6.2 待确认项与残余风险
- 本文档基于源码静态核对撰写，Codex、Gemini 与 Claude Desktop 的合并函数细节及单测执行结果待按需补充实测核验。
- 预设列表现为内置基线 + 远端增量合并结果；增量发布后的实际联动仍依赖「预设清单热更新」链路按预期工作。
