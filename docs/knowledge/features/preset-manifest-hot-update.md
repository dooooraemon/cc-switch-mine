---
id: "FEATURE-PRESET-MANIFEST-HOT-UPDATE"
title: "预设清单热更新"
document_type: "feature"
status: "draft"
targets:
  - "ALL"
keywords:
  - "预设热更新"
  - "预设清单"
  - "presets/manifest.json"
  - "Flexem"
  - "BUILTIN_PRESET_MANIFEST_VERSION"
  - "preset_sync"
  - "presetRegistry"
  - "presets-updated"
  - "ETag"
  - "304"
  - "版本仲裁"
  - "presetSyncEnabled"
  - "后台同步"
  - "安全白名单"
  - "合并注册表"
  - "模型清单"
source_files:
  - "presets/manifest.json"
  - "src-tauri/src/services/preset_sync.rs"
  - "src-tauri/src/services/provider/mod.rs"
  - "src-tauri/src/live/floor.rs"
  - "src-tauri/src/deeplink/codex_link.rs"
  - "src-tauri/src/codex_config.rs"
  - "src-tauri/src/commands/preset_sync.rs"
  - "src-tauri/src/settings.rs"
  - "src-tauri/src/lib.rs"
  - "src/lib/api/preset-sync.ts"
  - "src/lib/presetRegistry.ts"
  - "src/types.ts"
  - "src/config/claudeProviderPresets.ts"
  - "src/config/codexProviderPresets.ts"
  - "src/config/claudeDesktopProviderPresets.ts"
  - "src/config/geminiProviderPresets.ts"
  - "src/config/presetSearchAliases.ts"
  - "src/config/presetSortOrder.ts"
  - "src/config/commonProbeModels.ts"
  - "src/config/presetModelMetadata.ts"
  - "src/components/providers/forms/ProviderPresetSelector.tsx"
  - "src/components/providers/forms/ApplyPresetToEditDialog.tsx"
  - "src/components/settings/AboutSection.tsx"
  - "src/components/settings/SettingsPage.tsx"
  - "src/App.tsx"
  - ".github/workflows/ci.yml"
  - "vitest.workspace.ts"
  - "tests/utils/presetManifestFixture.ts"
  - "tests/config/presetManifest.test.ts"
  - "tests/config/flexemPresets.test.ts"
  - "tests/config/presetModelMetadata.test.ts"
  - "tests/lib/presetRegistry.test.ts"
  - "tests/components/PresetHotUpdate.integration.test.tsx"
entry_symbols:
  - "DEFAULT_PRESET_MANIFEST_URL"
  - "BUILTIN_PRESET_MANIFEST_VERSION"
  - "SUPPORTED_PRESET_SCHEMA_VERSION"
  - "PRESETS_UPDATED_EVENT"
  - "validate_manifest_for_app"
  - "ManifestArbitration"
  - "get_cached_remote_presets"
  - "refresh_remote_presets"
  - "get_preset_sync_status"
  - "spawn_background_loop"
  - "presetSyncApi"
  - "setRemotePresetsPayload"
  - "resetRemotePresetsStore"
  - "useRemotePresetsBootstrap"
  - "useRefreshRemotePresets"
  - "resolvePresetById"
  - "mergeAppPresets"
  - "getEffectivePresetMeta"
  - "useCommonProbeModelGroups"
  - "codexPresetModelSources"
related_documents:
  - "../CATALOG.md"
  - "./provider-preset-and-edit-sync.md"
  - "./model-connectivity-probe.md"
last_verified: "2026-12-22"
source_revision: "unavailable"
verified_by: "project-docs 增量同步（子代理）"
verification_scope: "2026-12-22 仅增量静态核对；测试结论引用任务归档，未重跑或进行实机验证"
invalidated_by:
  - "presets/manifest.json"
  - "src-tauri/src/services/preset_sync.rs"
  - "src-tauri/src/services/provider/mod.rs"
  - "src-tauri/src/live/floor.rs"
  - "src-tauri/src/deeplink/codex_link.rs"
  - "src-tauri/src/codex_config.rs"
  - "src-tauri/src/commands/preset_sync.rs"
  - "src-tauri/src/settings.rs"
  - "src-tauri/src/lib.rs"
  - "src/lib/api/preset-sync.ts"
  - "src/lib/presetRegistry.ts"
  - "src/types.ts"
  - "src/config/claudeProviderPresets.ts"
  - "src/config/codexProviderPresets.ts"
  - "src/config/claudeDesktopProviderPresets.ts"
  - "src/config/geminiProviderPresets.ts"
  - "src/config/presetSearchAliases.ts"
  - "src/config/presetSortOrder.ts"
  - "src/config/commonProbeModels.ts"
  - "src/config/presetModelMetadata.ts"
---

# 预设清单热更新

## 1. 一句话结论

应用从本仓库受控的 HTTPS 清单源 `presets/manifest.json` 拉取 Claude Code、Codex、Claude Desktop、Gemini 四个应用的预设增量，经 Schema、安全白名单、体积与版本仲裁校验后写入本地缓存，再由前端合并注册表即时叠加到内置预设基线，实现不重启应用、不重装 MSI、不中断运行中代理的预设与模型清单更新。

## 2. 目标与边界

### 2.1 功能目标

- 0 中断热更新：远端清单只包含预设增量（`upsert` / `hide`）、搜索别名、排序权重与探针候选模型，不触碰代理服务、数据库或各应用 live 配置。
- 启动即生效与离线容错：启动时读取本地已校验缓存，毫秒级合并；断网或远端不可达时回退内置基线，应用照常启动。
- 后台静默同步：启动后延迟 20 秒发起首次检查，此后每 6 小时检查一次；支持 ETag / `If-None-Match` 条件请求，命中 304 时严格跳过磁盘写入。
- 多入口手动刷新：添加供应商预设选择器、编辑页「从预设更新配置」弹窗、设置 → 关于均可展示当前预设版本并手动刷新。
- 安全与版本仲裁：整份拒绝不支持的 Schema、高于当前客户端的最低版本、非空凭据、脚本字段、越权/个人偏好键与非法 URL；远端版本不高于内置基线时丢弃过期覆盖。
- 全入口联动：添加供应商、编辑页按预设同步、测试可用模型候选、模型元数据补全与设置页状态展示均消费同一份有效预设快照。

### 2.2 非目标（不负责内容）

- 不热更新后端业务逻辑、前端页面逻辑或协议转换能力；这些仍通过安装包更新。
- 不自动修改或覆盖用户已保存的供应商卡片；老卡片更新仍需用户在「从预设更新配置」中勾选并保存。
- 不允许远端清单下发真实 API Key、Token、用量查询脚本或个人偏好类配置。
- 不包含 P2 规划项：自定义清单源 URL、内网 HTTP 源白名单、独立 SHA-256 校验文件下载、卡片编辑页/通知栏的更新角标。

## 3. 适用范围与平台差异

| 目标/环境 | 配置/条件 | 是否支持 | 入口符号 | 主要差异 | 依据 | 验证状态 |
|---|---|---|---|---|---|---|
| 桌面应用启动 | 任意有效设置 | 是 | `useRemotePresetsBootstrap` | 读取本地缓存并合并到内置基线，失败静默降级 | `src/lib/presetRegistry.ts`、`src/App.tsx` | 仅静态核对 |
| 后台自动检查 | `presetSyncEnabled = true` | 是 | `spawn_background_loop` | 启动后 20 秒首次检查，此后每 6 小时一次；关闭开关后跳过网络请求 | `src-tauri/src/services/preset_sync.rs`、`src-tauri/src/settings.rs` | 仅静态核对 |
| 手动刷新 | 任意有效设置 | 是 | `useRefreshRemotePresets` / `refresh_remote_presets` | 立即发起 HTTPS GET，返回「已更新 / 已是最新 / 失败」提示 | `src/lib/presetRegistry.ts`、`src-tauri/src/commands/preset_sync.rs` | 仅静态核对 |
| 自动同步关闭 | `presetSyncEnabled = false` | 部分 | `get_preset_sync_enabled` | 仅禁用后台定时检查，手动刷新与缓存加载仍可用 | `src-tauri/src/settings.rs`、`src-tauri/src/services/preset_sync.rs` | 仅静态核对 |
| 测试环境 | `cfg!(test)` | 部分 | `spawn_background_loop` | 后台循环直接返回，避免单测触发真实网络与定时器 | `src-tauri/src/services/preset_sync.rs` | 仅静态核对 |
| 远端源默认地址 | 受控 `main` 分支 | 是 | `DEFAULT_PRESET_MANIFEST_URL` | `https://raw.githubusercontent.com/dooooraemon/cc-switch-mine/main/presets/manifest.json` | `src-tauri/src/services/preset_sync.rs` | 仅静态核对 |

## 4. 端到端执行链路

1. **仓库清单源**：`presets/manifest.json` 为 v1 权威清单源（当前 `manifestVersion = "2026.12.22.1"`、`minAppVersion = "4.0.59"`），已承载全部 7 条 Flexem 预设的 `upsert` 定义（`claude` 2 条：`Flexem-Claude/Gemini/DS`、`Flexem-GPT`，自 `2026.12.17.1` 起其 `settingsConfig.env` 不再声明 `ANTHROPIC_MODEL`、默认模型由 `stackModels` 首行决定；`codex` 2 条：`Flexem-Claude`、`Flexem-GPT/Gemini/DS(codex)`；`claudeDesktop` 3 条：`Flexem-Claude`、`Flexem-Claude/Gemini/DS`、`Flexem-GPT`；`gemini` 与各应用 `hide` 列表为空；已统一移除 `gpt-6.2-astra` 并保持 `gemini-3.8-flash` 移除状态；`2026.12.22.1` 起 4 条含 Opus 的 Flexem 预设将 `claude-opus-5-5` 替换为 `claude-opus-5-6`）；`searchAliases`、`sortWeights`、`commonProbeModels` 当前仍为空对象 `{}`（Flexem 预设的搜索别名与排序权重按预设名保留在 `src/config/presetSearchAliases.ts` 与 `src/config/presetSortOrder.ts`）。内置静态基线 `BUILTIN_PRESET_MANIFEST_VERSION` 维持 `"2026.12.13.1"`，`src/config/*ProviderPresets.ts` 仅保留官方与托管 OAuth 预设，不再保留 Flexem 预设副本。
2. **后端拉取与校验**：`refresh_remote_presets` 使用 `crate::proxy::http_client::https_only()`（继承全局代理、禁止 HTTP 降级）发起 GET，超时 15 秒、响应体硬上限 1 MiB（流式接收与 gzip 解压后均限制）；携带缓存 ETag 作为 `If-None-Match`。
3. **版本仲裁与缓存落盘**：`validate_manifest_for_app` 返回 `Active` / `Outdated` / `Incompatible`；只有 `Active` 清单写入 `presets-cache.json` 的 `manifest` 字段，`Outdated` 丢弃覆盖但保留 `etag` / `last_checked_at`，`Incompatible` 拒绝本次清单且不覆盖旧缓存。
4. **前端加载与事件桥接**：`useRemotePresetsBootstrap` 先经 `presetSyncApi.getCachedRemotePresets()` 拉取本地有效载荷，再监听 `presets-updated` 事件；两者都调用 `setRemotePresetsPayload` 更新外部 store，并同步 TanStack Query 缓存。
5. **合并注册表**：`buildEffectivePresetSnapshot` 以内置预设为基线，逐个应用执行 `mergeAppPresets`，并浅合并搜索别名与排序权重；任何无覆盖的数组/对象直接返回内置引用，保证引用稳定。
6. **业务入口消费**：表单、编辑页同步弹窗、探针模型选择器、模型元数据补全、设置页均订阅同一份有效快照，热更新后立即重渲染。
7. **手动刷新**：`useRefreshRemotePresets` 调用 `refresh_remote_presets`，成功时写入 store/Query 缓存并提示版本号，失败时提示原因但不打断当前编辑草稿。

## 5. 清单契约（v1）

### 5.1 顶层字段

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `schemaVersion` | number | 是 | 当前客户端仅支持 `1`；不等于 1 返回 `Incompatible`。 |
| `manifestVersion` | string | 是 | 点分数字版本（如 `2026.12.15.1`），按数值逐段比较，缺段按 0 处理。 |
| `minAppVersion` | string | 否 | 语义化版本；当前应用版本低于它时返回 `Incompatible`。 |
| `updatedAt` | string | 否 | 更新时间元数据，仅展示用途。 |
| `notes` | string | 否 | 更新说明，展示在设置 → 关于。 |
| `claude` / `codex` / `claudeDesktop` / `gemini` | object | 否 | 每项仅允许 `upsert`（对象数组）与 `hide`（非空字符串数组）。 |
| `searchAliases` | Record<string, string> | 否 | 预设名称到搜索别名的映射，键不得为空。 |
| `sortWeights` | Record<string, number> | 否 | 预设名称到排序权重的映射，值为有限整数。 |
| `commonProbeModels` | Record<string, string[]> | 否 | 厂商/分组名到探针候选模型的映射，键与模型名不得为空。 |

### 5.2 应用补丁语义

- `upsert`：每项必须带非空 `name`，同一应用内名称不得重复；同名项原位覆写，新名称追加到列表末尾。
- `hide`：只把同名预设标记为 `hidden = true`，不删除数组元素，保证既有下标 ID 不漂移。
- 合并顺序：先隐藏、再按 `upsert` 覆写/追加，最终数组长度不减少。
- 无任何补丁时前端直接返回内置数组引用，不做深拷贝。

### 5.3 IPC 契约

| Tauri 命令 | 入参 | 返回 | 说明 |
|---|---|---|---|
| `get_cached_remote_presets` | 无 | `RemotePresetsPayload` | 读取本地缓存并复验/仲裁，失败时返回内置基线载荷。 |
| `refresh_remote_presets` | 无 | `PresetRefreshResult` | 发起 HTTPS 条件请求；有效清单变化时推送 `presets-updated` 事件。 |
| `get_preset_sync_status` | 无 | `PresetSyncStatus` | 在载荷基础上附带 `enabled` 与内存态 `lastError`。 |

`RemotePresetsPayload` 字段：`manifest`、`effectiveVersion`、`builtinVersion`、`source`（`"remote"` / `"builtin"`）、`sourceUrl`、`fetchedAt`、`lastCheckedAt`、`notes`。

## 6. 安全校验与版本仲裁

### 6.1 全局校验

- 顶层只允许 `MANIFEST_TOP_LEVEL_KEYS` 列出的键，出现未知顶层键整份拒绝。
- 递归扫描整棵 JSON：任何层级的 `usage_script` / `usageScript` 一律拒绝。
- 凭据键判定复用 `ProviderService::is_sensitive_config_key`，并补充清单/Codex 特有的 `http_headers`、`env_http_headers`、`*token`、`agent_identity` 等键；命中凭据键时仅允许缺失、`null` 或空字符串，任何非空值整份拒绝。
- 所有 URL 字段（`websiteUrl`、`apiKeyUrl`、`modelsUrl`、`baseUrl`、`baseURL` 与 `endpointCandidates[]`）非空时仅允许 `http://` / `https://` 且必须有主机名，拒绝空白与控制字符；允许 `${...}` 占位符模板。

### 6.2 分应用白名单

| 应用 | 关键校验 |
|---|---|
| Claude (`claude.upsert`) | `settingsConfig` 顶层有且仅有 `env`；`env` 键必须落在 `live::floor::claude_floor_env` 或 `claude_exclusive_env` 白名单；`ANTHROPIC_BASE_URL` 非空时必须为合法 http(s)；`modelsUrl` 非空时必须与同项 `ANTHROPIC_BASE_URL` 严格同源（协议、主机、端口一致），基准地址缺失/为空/不可解析或不同源均拒绝；`modelsUrl` 缺失或为 `null` 允许。 |
| Codex (`codex.upsert`) | `auth` 仅允许空对象或仅含 `OPENAI_API_KEY` 且值为 `null` / `""`，并拒绝 `codex_auth_has_credential_login_material` 认定的登录材料；`config` 必须是合法 TOML，顶层键仅允许 `model_provider`、`model`、`model_reasoning_effort`、`review_model`、`model_verbosity`、`model_context_window`、`model_auto_compact_token_limit`、`model_providers`；`[model_providers.*]` 采用显式白名单，白名单外键无论值是否为空一律拒绝；`model_catalog_url` 必须与同表 `base_url` 同源。 |
| Claude Desktop (`claudeDesktop.upsert`) | `mode` 必须为 `direct` 或 `proxy`；`baseUrl` 必须为合法 http(s)；`modelRoutes` 每项必须含非空 `routeId` 与 `upstreamModel`。 |
| Gemini (`gemini.upsert`) | `settingsConfig` 为空或仅允许 `env`；`GOOGLE_GEMINI_BASE_URL` 必须为合法 http(s)。 |

### 6.3 版本仲裁

| 条件 | 结论 | 行为 |
|---|---|---|
| `schemaVersion != 1` 或 `minAppVersion > 当前应用版本` | `Incompatible` | 刷新时返回错误、不覆盖旧缓存；读取缓存时降级内置基线并清空 ETag。 |
| `manifestVersion > BUILTIN_PRESET_MANIFEST_VERSION` | `Active` | 清单生效并写入缓存，`source = "remote"`。 |
| `manifestVersion <= BUILTIN_PRESET_MANIFEST_VERSION` | `Outdated` | 丢弃远端覆盖，`source = "builtin"`，仍保留 ETag 与检查时间供下次条件请求。 |

## 7. 异常路径与关键约束

- **网络失败**：绝不覆盖磁盘上已有的有效缓存；手动调用返回可读错误，后台循环仅 `log::warn!` 静默吞错，最近错误保存在内存态 `LAST_SYNC_ERROR` 供设置页展示。
- **缓存读取失败**：文件缺失、超过 4 MiB、JSON 损坏或校验/仲裁失败时静默降级内置基线，不阻断启动；读取超限前先通过 `fs::metadata` 拦截。
- **304 Not Modified**：严格跳过磁盘写入，仅更新内存态 `LAST_CHECKED_AT`；构包时取磁盘与内存检查时间的较大值。
- **体积与超时**：网络响应硬上限 1 MiB（含 gzip 解压后），请求超时 15 秒；本地缓存读写上限 4 MiB。
- **并发与磁盘安全**：缓存读写由 `PRESET_CACHE_LOCK` 串行化，网络刷新由 `REFRESH_IN_FLIGHT` 异步锁串行化；异步链路经 `spawn_blocking` 执行阻塞 I/O，写盘采用紧凑序列化 + `atomic_write` 原子替换。
- **代理零中断红线**：全流程只读写预设缓存并发送 HTTPS GET，绝不接触 `ProxyService`、SQLite 数据库或应用 live 配置文件。
- **远端回退**：远端清单从高版本回落到内置基线时，`PresetRefreshResult.updated` 为 `true`，前端会收到事件并刷新展示。
- **首次离线与旧缓存过渡**：内置静态基线（`BUILTIN_PRESET_MANIFEST_VERSION = "2026.12.13.1"`）仅保留官方与托管 OAuth 预设，不包含 Flexem 预设；全新安装且从未联网同步（无 `presets-cache.json`）时预设列表暂不显示 Flexem（已保存卡片不受影响），联网拉取清单后追加显示。已安装旧客户端若保留 `2026.12.13.2` 等旧缓存，在首次后台检查（约 20 秒）或手动刷新升级至 `2026.12.22.1` 前仍沿用旧缓存条目。

## 8. 前端合并注册表与界面接入

### 8.1 合并规则

- `mergeAppPresets`：无补丁时返回内置引用；有补丁时 `structuredClone` 内置数组，建立 `name -> index` 映射，`hide` 置 `hidden = true`，`upsert` 同名原位替换、新名称追加末尾。
- `mergeSearchAliases` / `mergeSortWeights`：补丁为空时返回内置引用，否则浅合并 `{ ...builtin, ...patch }`。
- `resolvePresetById`：优先解析稳定名称键 `<prefix>:<name>`，再回退旧下标格式 `<prefix>-<index>`；四个前缀为 `claude`、`codex`、`claude-desktop`、`gemini`。
- 预设 ID 演进：当前表单入口仍输出 `<prefix>-<index>` 以兼容既有金标快照；由于合并不删除元素，隐藏项不会造成下标漂移，回查统一经 `resolvePresetById` 兼容双格式。

### 8.2 响应式状态

- 模块级外部存储保存当前 `RemotePresetsPayload` 与引用记忆化的 `EffectivePresetSnapshot`（模块变量 `currentPayload` / `currentSnapshot` 与订阅者集合）。
- 通过 `useSyncExternalStore` 暴露 `useEffectiveClaudePresets`、`useEffectiveCodexPresets`、`useEffectiveClaudeDesktopPresets`、`useEffectiveGeminiPresets`、`useEffectiveSearchAliases`、`useEffectiveSortWeights`、`useEffectiveRemoteCommonProbeModels`、`useEffectivePresetMeta`。
- `useRemotePresetsBootstrap` 在 `App.tsx` 挂载一次：拉取本地缓存（`retry: false`、`staleTime: Infinity`）并订阅 `presets-updated` 事件。
- `useRefreshRemotePresets` 可选读取 `QueryClientContext`（无 Provider 的单测不报错），带 `mountedRef` 卸载守卫，并通过 toast 提示结果。

### 8.3 界面接入点

| 入口 | 行为 |
|---|---|
| 添加供应商预设选择器 | 顶部展示 `preset-version-badge`（版本号 + 来源），并提供 `preset-refresh-button` 手动刷新；搜索/排序消费有效别名与权重。 |
| 编辑页「从预设更新配置」弹窗 | 标题行展示当前预设版本与刷新按钮；搜索同步匹配热更新别名；应用后仍保留 API Key、备注、用量脚本与自定义请求头。 |
| 设置 → 关于 | 展示当前预设版本、来源、内置基线版本、上次检查/同步时间、更新说明、最近错误与清单地址；提供「刷新预设」按钮和「自动同步预设清单」开关，开关通过 `onAutoSave({ presetSyncEnabled })` 持久化。 |
| 供应商表单与回查 | `ProviderForm`、`ClaudeDesktopProviderForm`、`ClaudeFormFields`、`AddProviderDialog`、`useProviderCategory` 改用有效预设与 `resolvePresetById`；`GeminiProviderPreset` 新增 `hidden` 并在表单中过滤。 |
| 测试可用模型 | `ProbeModelsPicker` 使用 `useCommonProbeModelGroups`，把内置模型、有效预设模型与远端 `commonProbeModels` 去重合并；未知分组以 `remote:<分组名>` 保留。 |
| 模型元数据补全 | `codexPresetModelSources` 按有效 Codex 预设数组引用记忆化，热更新后自动失效重算。 |

## 9. 验证方法与待确认项

### 9.1 验证方法

- 后端单测：`cargo test --manifest-path src-tauri/Cargo.toml --lib preset_sync`（含 `repository_manifest_passes_validation`，校验仓库 `presets/manifest.json` 在携带非空增量时版本严格高于 `BUILTIN_PRESET_MANIFEST_VERSION`）、`cargo test --manifest-path src-tauri/Cargo.toml --lib settings`。
- 前端类型检查与单测：`pnpm typecheck`、`pnpm test:unit`；重点关注：
  - `tests/config/presetManifest.test.ts`：仓库清单 Schema/安全/白名单与版本严格递增校验，并与 Rust 常量及 `deeplink::codex_link::TABLE_KEYS` 做镜像一致性断言；
  - `tests/config/flexemPresets.test.ts` 与 `tests/config/presetModelMetadata.test.ts`：通过 `tests/utils/presetManifestFixture.ts`（`installRepoPresetManifest()` / `REPO_PRESET_MANIFEST`）注入仓库清单后，验证 7 条 Flexem 预设及 `ag.fbox360.com` 元数据豁免；
  - `tests/lib/presetRegistry.test.ts`：合并策略、下标不变性、别名/权重、探针模型与 Codex 元数据；
  - `tests/components/PresetHotUpdate.integration.test.tsx`：编辑弹窗保留 API Key、预设选择器刷新、探针模型联动与设置页状态。
- CI 与测试隔离：`.github/workflows/ci.yml` 在 `backend` 与 `frontend` 的 `paths-filter` 中加入 `presets/**`；`frontend-contracts` 任务运行 `presetManifest.test.ts`；`vitest.workspace.ts` 将纯只读的 `presetManifest.test.ts` 保留在 `NODE_UNISOLATED_INCLUDE`，将写入模块级 `presetRegistry` store 的 `presetModelMetadata.test.ts` 放入 `NODE_ISOLATED_INCLUDE`。

### 9.2 待确认项与残余风险

- 本文档本次仅完成静态源码与配置核对，未在本轮文档维护会话内实际执行上述 Rust/前端测试或真机网络热更新；测试断言与 CI 行为以源码/配置为准。
- 仓库 `presets/manifest.json`（`2026.12.22.1`）已承载 `claude` / `codex` / `claudeDesktop` 共 7 条 Flexem 预设的 `upsert` 增量，`gemini`、`hide` 及 `searchAliases` / `sortWeights` / `commonProbeModels` 仍为空；从 `DEFAULT_PRESET_MANIFEST_URL` 真机联网拉取并触发端到端热更新的实机冒烟仍待验证。
- 默认清单源指向 `dooooraemon/cc-switch-mine` 的 `main` 分支 Raw 地址；仓库迁移、分支或路径调整时必须同步更新 `DEFAULT_PRESET_MANIFEST_URL`。
- `minAppVersion = "4.0.59"` 与 `BUILTIN_PRESET_MANIFEST_VERSION = "2026.12.13.1"` 须随安装包版本/基线更新同步维护：当前有意保留内置基线为 `2026.12.13.1`，使 `2026.12.22.1` 清单在版本仲裁中始终判为 `Active`（同时避免破坏现有版本仲裁单测基准）；若后续将内置基线提升至更高版本，清单 `manifestVersion` 须继续严格大于基线，否则将触发 `Outdated` 回退。

## 2026-12-19 清单增量

7 条 Flexem 预设数量不变；三张混合卡加入 Helium 并按系列、复杂任务定位排序。仅修改清单，不引入运行时排序，不自动改写已有卡片。模型、路由和定价边界见 [预设与编辑同步](./provider-preset-and-edit-sync.md)。远端发布与实际热更新尚未在本次验证。

本节依据当前源码差异与 `TaskList/20261219-02-CLI副本与模型预设改造/03_收尾汇报.md` 增量维护；本次未重跑测试或构建，归档测试结果不代表真实升级或模型 API 实测，状态保持 `draft`。

## 2026-12-22 清单增量

`presets/manifest.json` 递增为 `manifestVersion = "2026.12.22.1"`、`updatedAt = "2026-12-22T00:00:00Z"`，4 条含 Opus 的 Flexem 预设中的 `claude-opus-5-5` 直接替换为 `claude-opus-5-6`（保留 `[1m]`、顺序、窗口、模态与思考档位，不写 `ANTHROPIC_MODEL`）；`BUILTIN_PRESET_MANIFEST_VERSION = "2026.12.13.1"` 与 `minAppVersion = "4.0.59"` 保持不变。通用能力同步与兼容边界见 [预设与编辑同步](./provider-preset-and-edit-sync.md)。

本节依据当前源码差异与 `TaskList/20261222-01-Opus5.6与Antigravity代理改造/03_收尾汇报.md` 增量维护；本次未重跑测试或构建，未验证远端发布与实际联网热更新，状态保持 `draft`。
