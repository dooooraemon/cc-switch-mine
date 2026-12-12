---
id: "FEATURE-SKILLS-SYNC-RESYNC-CONFLICT"
title: "Skills 按应用同步与重新同步冲突替换"
document_type: "feature"
status: "draft"
targets:
  - "ALL"
keywords:
  - "Skills 同步方式"
  - "按应用同步"
  - "skillSyncMethodByApp"
  - "SkillSyncMethodByApp"
  - "跟随全局"
  - "立即重新同步"
  - "resync_all_apps"
  - "同名冲突"
  - "SkillSyncConflict"
  - "overwrite_resync_skill_conflicts"
  - "SkillsResyncConflictDialog"
  - "WSL 复制回退"
source_files:
  - "src-tauri/src/settings.rs"
  - "src-tauri/src/services/skill.rs"
  - "src-tauri/src/services/skill/sync.rs"
  - "src-tauri/src/services/skill/update.rs"
  - "src-tauri/src/commands/skill.rs"
  - "src-tauri/src/lib.rs"
  - "src-tauri/src/services/skill/tests.rs"
  - "src/types.ts"
  - "src/lib/api/skills.ts"
  - "src/hooks/useSkills.ts"
  - "src/components/skills/useSkillsResync.ts"
  - "src/components/skills/SkillsResyncConflictDialog.tsx"
  - "src/components/skills/SkillsStorageSheet.tsx"
  - "src/components/skills/UnifiedSkillsPanel.tsx"
  - "src/i18n/locales/zh.json"
  - "tests/components/SkillsStorageSheet.test.tsx"
  - "tests/components/UnifiedSkillsPanel.test.tsx"
entry_symbols:
  - "SkillSyncMethodByApp"
  - "AppSettings.skill_sync_method_by_app"
  - "get_skill_sync_method_for_app"
  - "get_skill_sync_method"
  - "SkillSyncConflict"
  - "SkillResyncConflictTarget"
  - "SkillAppSyncOutcome.conflicts"
  - "SkillAppSyncReport"
  - "SkillDestinationConflictError"
  - "get_sync_method_for_app"
  - "sync_to_app_dir_inner"
  - "sync_method_for_update"
  - "update_managed_skill_files"
  - "resync_all_apps"
  - "overwrite_resync_conflicts"
  - "overwrite_resync_skill_conflicts"
  - "useOverwriteResyncSkillConflicts"
  - "useSkillsResync"
  - "SkillsResyncConflictDialog"
related_documents:
  - "../CATALOG.md"
last_verified: "2026-12-13"
source_revision: "unavailable"
verified_by: "project-docs 模式 B 文档同步"
verification_scope: "仅静态源码核对"
invalidated_by:
  - "src-tauri/src/settings.rs"
  - "src-tauri/src/services/skill.rs"
  - "src-tauri/src/services/skill/sync.rs"
  - "src-tauri/src/services/skill/update.rs"
  - "src-tauri/src/commands/skill.rs"
  - "src/lib/api/skills.ts"
  - "src/components/skills/useSkillsResync.ts"
  - "src/components/skills/SkillsResyncConflictDialog.tsx"
---

# Skills 按应用同步与重新同步冲突替换

## 1. 一句话结论

Skills 同步方式由「单一全局配置」升级为「全局默认 + 按应用覆写」：`AppSettings.skill_sync_method_by_app` 保存每个应用的可选覆盖，统一由 `get_skill_sync_method_for_app` 解析出生效方式；「立即重新同步」在 `AppType::Agy | AppType::Copilot` 目标目录遇到同名不同内容时，不再只报错，而是把冲突结构化返回前端，由 `SkillsResyncConflictDialog` 汇总勾选后调用受限的 `overwrite_resync_conflicts` 强制覆盖。

## 2. 目标与边界

### 2.1 功能目标
- 在「存储与同步」中保留全局默认同步方式（`auto` / `symlink` / `copy`），同时为 `claude` / `codex` / `agy` / `copilot` 四个应用各自提供「跟随全局 / 自动 / 软链接 / 复制」覆盖项。
- 配置即时持久化，缺失字段的旧 `settings.json` 正常反序列化，所有应用默认回退全局方式。
- 按应用同步方式覆盖所有生效路径：启用、安装、从备份恢复、存储位置迁移后的投影、Skill 更新，以及「立即重新同步」。
- 「立即重新同步」先同步无冲突项；若返回冲突，弹窗列出「应用 + Skill 名称 + 目录」，默认全选，允许逐项勾选后仅替换选中项，或跳过保留原状。
- 两个「立即重新同步」入口（Skills 页「⋯」菜单与「存储与同步」对话框）共享同一套 `useSkillsResync` 逻辑与冲突弹窗。

### 2.2 非目标（不负责内容）
- 不改变卸载、静默后台同步、供应商切换自动同步等非「立即重新同步」场景对外部同名 Skill 的默认保护逻辑。
- 不新增同步传输方式，仍仅支持 `auto` / `symlink` / `copy` 三种。
- 不向 `AppType::ClaudeDesktop` 暴露 Skills 同步配置；后端同步路径对该应用直接返回成功。
- 不改变存储位置迁移（`~/.cc-switch/skills` 与 `~/.agents/skills`）的核心规则。

## 3. 适用范围与平台差异

| 目标/环境 | 配置/条件 | 是否支持 | 入口符号 | 主要差异 | 依据 | 验证状态 |
|---|---|---|---|---|---|---|
| `claude` / `codex` / `agy` / `copilot` | 全局 `skillSyncMethod` + 可选 `skillSyncMethodByApp[app]` | 是 | `get_skill_sync_method_for_app` | 应用覆写优先，否则回退全局 | `src-tauri/src/settings.rs` | 仅静态核对 |
| `claude-desktop` | 任意 | 否（跳过同步） | `sync_to_app_dir_inner` | 直接 `Ok(())`；`SkillSyncMethodByApp::for_app` 返回 `None` | `src-tauri/src/settings.rs`、`src-tauri/src/services/skill/sync.rs` | 仅静态核对 |
| WSL 目标路径 | 生效方式为 `Auto` | 降级为复制 | `sync_to_app_dir_inner` / `sync_method_for_update` | 目录软链接在 WSL 下会 `ERROR_ACCESS_DENIED`，故直接走复制 | `src-tauri/src/services/skill/sync.rs`、`src-tauri/src/services/skill/update.rs` | 仅静态核对 |
| Agy / Copilot 目标目录 | 目标已存在同名不同内容 | 冲突需用户确认 | `inspect_pi_skill_destination` -> `SkillDestinationConflictError` | 其他应用路径不触发该保护检查 | `src-tauri/src/services/skill/sync.rs` | 仅静态核对 |

## 4. 端到端执行链路

1. **配置读写与解析**
   - 前端 `Settings.skillSyncMethod` 为全局默认，`Settings.skillSyncMethodByApp?: Partial<Record<SkillSyncAppId, SkillSyncMethod>>` 为按应用覆盖（`src/types.ts`）。
   - `SkillsStorageSheet` 通过 `handlePerAppSync` 维护 `perAppSync`：选择 `"inherit"` 时删除该键，否则写入对应方式；空对象时向 `updateSettings` / `autoSaveSettings` 传 `undefined`，避免写出空结构。
   - 后端 `SkillSyncMethodByApp` 的四个字段均为 `Option<SyncMethod>` 且 `skip_serializing_if = "Option::is_none"`；`AppSettings.skill_sync_method_by_app` 使用 `#[serde(default, skip_serializing_if = "SkillSyncMethodByApp::is_empty")]`，全空时不写入 `settings.json`。
   - 生效值统一由 `get_skill_sync_method_for_app(app)` 计算：`skill_sync_method_by_app.for_app(app).unwrap_or(skill_sync_method)`；`get_skill_sync_method()` 仍保留为全局读取入口。

2. **同步投影**
   - `SkillService::sync_to_app_dir(directory, app)` 委托 `sync_to_app_dir_inner(directory, app, false)`；内部先做 `require_valid_directory`、`validate_sync_source_dir`（SSOT 源必须含 `SKILL.md`）和 `get_distinct_app_skills_dir`（禁止目标与 SSOT 重叠），再按 `get_sync_method_for_app(app)` 执行链接或复制，并保留 `Auto + is_wsl_path(dest) => Copy` 规则。
   - Skill 更新链路由 `update_managed_skill_files` 处理：`deployments` 与尚未落盘、以 `(PathBuf, AppType)` 传入的 `native_targets` 均通过 `sync_method_for_update(app, destination)` 读取按应用方式；`Copy` 强制复制，`Symlink` 强制建链且失败直接报错，`Auto` 延续既有软链接形态或复制回退。
   - 存储迁移 `migrate_storage` 在完成文件移动后调用 `sync_to_app_unlocked` 重投影，并把 `failed_skills` 与 `conflicts` 一并写入 `MigrationResult.errors`，不吞掉冲突信息。

3. **重新同步与冲突分流**
   - `SkillService::resync_all_apps(db)` 对 `AppType::all().filter(is_sync_managed_app)` 逐应用调用 `sync_to_app_unlocked`，返回 `Vec<SkillAppSyncOutcome>`；`ok` 需同时满足无整体错误、无失败 Skill、无冲突项。
   - `sync_to_app_unlocked` 在 `inspect_pi_skill_destination` 返回 `SkillDestinationConflictError` 时，通过 `err.downcast_ref` 把它放入 `SkillAppSyncReport.conflicts`；其他错误进入 `failed_skills`，不做错误字符串匹配。
   - `inspect_pi_skill_destination` 仅当目标是 SSOT 软链接或与源哈希一致的副本时视为匹配，否则返回冲突错误，错误文案与改造前逐字一致。
   - 前端 `useSkillsResync` 展平全部 `conflicts`；无冲突时沿用原 `toast.success` / `toast.warning` 逻辑；有冲突时保存冲突项与非冲突失败项，默认全选并打开 `SkillsResyncConflictDialog`。
   - 弹窗确认后，`useOverwriteResyncSkillConflicts` 调用 `skillsApi.overwriteResyncConflicts(targets)` -> Tauri 命令 `overwrite_resync_skill_conflicts` -> `SkillService::overwrite_resync_conflicts`。跳过则保留目标目录旧 Skill，并按是否存在其他失败给出不同 toast。
   - `useOverwriteResyncSkillConflicts` 的 `mutationKey` 为 `[...SKILLS_RESYNC_MUTATION_KEY, "overwrite"]`，使 `useIsResyncingSkills()` 的前缀匹配同时覆盖两阶段流程，避免并发重建同一目录。

4. **强制覆盖的安全校验**
   - `overwrite_resync_conflicts` 只接受 `(app, directory)` 列表；空列表直接返回空结果。
   - 执行前持有 `skill_state_read_guard()`，读取 `db.get_all_installed_skills()`，按 `(app, directory)` 去重并按应用分组。
   - 逐项校验：`AppType::from_str` 合法、`is_sync_managed_app` 为真（排除 `ClaudeDesktop`）、`require_valid_directory` 通过、Skill 已在数据库安装（精确匹配优先，其次忽略大小写）、且 `skill.apps.is_enabled_for(&app)` 为真。
   - 通过校验后调用 `sync_to_app_dir_inner(..., true)` 跳过同名内容保护，但仍强制执行 SSOT 源校验与目标非 SSOT 校验；失败项按应用汇总进 `failed_skills`，非法应用单独形成失败 outcome。

## 5. 异常路径与关键约束

- **旧配置兼容**：缺少 `skillSyncMethodByApp` 的旧配置反序列化为空结构，所有应用回退全局；未设置任何覆盖时不会写出多余 JSON 键，降级回旧版本也不产生异常字段。
- **保护逻辑边界**：只有「立即重新同步」的冲突确认路径传入 `overwrite_existing = true`；其他调用方（启用、安装、恢复、后台同步）仍走 `false`，保留 Agy / Copilot 的同名保护。
- **SSOT 完整性**：强制覆盖前仍校验源目录含 `SKILL.md`，且目标目录不得与 SSOT 重叠，避免前端异常参数导致主副本被删除。
- **并发与时序**：`resync_all_apps` 与 `overwrite_resync_conflicts` 均持有 `skill_state_read_guard()`；前端两阶段共享 mutation key，避免同一目录并发重建。
- **结果反馈**：全部替换成功、部分跳过、存在失败、传输异常分别对应 `resyncDone`、`resyncReplacedWithSkipped`、`resyncPartial`、`common.error`；跳过且无其他失败时使用 `resyncConflictsSkipped`。

## 6. 验证方法与待确认项

### 6.1 验证方法
- 后端单元测试（`src-tauri/src/services/skill/tests.rs`）：
  - `sync_to_app_dir_uses_the_per_app_sync_method`
  - `update_managed_skill_files_honors_per_app_copy_for_new_native_targets`
  - `resync_all_apps_returns_conflicts_separately_from_failures`
  - `overwrite_resync_conflicts_replaces_only_authorized_targets`
  - 设置层：`skill_sync_method_by_app_round_trips_and_old_files_stay_empty`、`get_skill_sync_method_for_app_falls_back_to_the_global_method`
- 命令：`cargo test --manifest-path src-tauri/Cargo.toml services::skill::tests::` 与 `cargo test --manifest-path src-tauri/Cargo.toml settings::`
- 前端：`pnpm typecheck`；`pnpm test:unit tests/components/SkillsStorageSheet.test.tsx tests/components/UnifiedSkillsPanel.test.tsx`（覆盖按应用保存/清除、冲突确认替换、跳过保留、⋯ 菜单入口）。

### 6.2 待确认项与残余风险
- 本文档基于当前工作区源码静态核对撰写，尚未记录上述测试命令与端到端实测的执行结果；状态保持 `draft`。
- 弹窗打开期间若用户手动修改目标目录，确认覆盖会以 SSOT 直接替换目标内容，这与用户显式选择「直接替换旧 Skill」的预期一致。
