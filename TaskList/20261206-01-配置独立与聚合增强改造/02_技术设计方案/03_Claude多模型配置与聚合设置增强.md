# 子方案 03：Claude 多模型配置与聚合设置增强

## 1. 方案基线与需求引用

- **基线日期**：2026-12-06
- **前置依赖**：子方案 02 完成并通过验证
- **需求引用**：[../01_详细需求.md](../01_详细需求.md) 中的需求 3、5、6、7

## 2. 已确认的决定

| 事项 | 决定 |
|------|------|
| Claude 模型配置形式 | 完全替换为多模型列表：统一配置任意数量模型（显示名、模型 ID、1M、自动压缩阈值），写入 `modelPicker` 与 `modelSettings`；第一行为默认模型，打开旧卡片自动导入原四档 |
| Claude 聚合子代理控制 | 拆分为两个独立开关：「强制指定子代理模型（`CLAUDE_CODE_SUBAGENT_MODEL_FORCE="1"`）」与「禁止 Fork 子代理（`CLAUDE_CODE_FORK_SUBAGENT="0"`）」 |
| Codex 聚合模型选择范围 | 子代理模型与自动审批模型均可选当前聚合所有卡片（含默认卡片与成员卡片）的所有模型 |
| 聚合模式配置保留 | 尽量保留每个模型的独立配置（Claude `modelSettings` / `autoCompactWindow`、Codex 模型目录条目）与默认卡片自定义配置 |

## 3. 背景、目标与非目标

- **目标**：
  1. 解除 Claude Code 卡片最多 4 个模型的限制，改为 `modelPicker` + `modelSettings` 多模型列表，支持单模型配置 `autoCompactWindow`。
  2. 为 Claude Code 补齐与 Codex 一致的聚合设置体验（开启弹窗 + 页签右上角「聚合设置」按钮 + 侧边栏设置抽屉），支持指定子代理模型及独立勾选 `CLAUDE_CODE_SUBAGENT_MODEL_FORCE="1"` 与 `CLAUDE_CODE_FORK_SUBAGENT="0"`。
  3. 放开 Codex 聚合设置页及弹窗中子代理模型与自动审批模型的选择范围至当前聚合全部卡片的全部模型。
  4. 聚合模式下完整保留各模型独立配置与默认卡片配置。
- **非目标**：
  - 不更改底层模型 ID 编码协议（继续沿用 `ccs-claude-<key>--<model>[1m]` 与 `ccs-<key>/<slug>`）。

## 4. 现状与关键约束（基于源码证据）

1. **Claude 模型配置**：
   - `ClaudeFormFields.tsx` 在非聚合模式下仅提供 Opus / Sonnet / Haiku / Fable 4 个固定模型输入框；聚合模式下才展示 `ClaudeStackModelsField` 多模型列表。
   - `ClaudeStackModel`（`src-tauri/src/provider.rs` & `src/types.ts`）目前仅有 `model`、`displayName`、`oneM`，缺少 `autoCompactWindow`。
2. **Claude 聚合设置缺失**：
   - `SwitchModePanel.tsx` 仅在 `app === "codex"` 时传入 `onOpenStackSettings` 与渲染 `StackSettingsSheet`，且 `ModeDialog.tsx` 的 `stackSubagent` 仅在 `app === "codex"` 时构造。
   - `settings.rs` 尚无 Claude 聚合子代理的设备级字段。
3. **Codex 聚合可选模型受限**：
   - `codex_direct.rs` 的 `stack_subagent_choices` 仅遍历外部传入的成员，而 `SwitchModePanel.tsx` 与 `ModeDialog.tsx` 又过滤掉了 `model.providerId !== routeId` 的默认卡片模型。

## 5. 设计决策与冲突说明

### 5.1 Claude 多模型列表 `modelPicker` + `modelSettings`（需求 6）

1. **数据结构扩展**：
   - `src-tauri/src/provider.rs` 的 `ClaudeStackModel` 增加 `#[serde(default, skip_serializing_if = "Option::is_none")] pub auto_compact_window: Option<u64>;`。
   - `src/types.ts` 的 `ClaudeStackModel` 增加 `autoCompactWindow?: number;`。
2. **表单列表升级（`ClaudeStackModelsField.tsx`）**：
   - 在每行增加「自动压缩阈值」数字输入框（`autoCompactWindow`，单位 token，留空则不写入）。
   - 保留 `FetchedModelPicker` 批量勾选与「手动添加」按钮，支持添加任意数量模型。
3. **统一替换四档输入框（`ClaudeFormFields.tsx` & `ProviderForm.tsx`）**：
   - 直连、路由、聚合模式统一使用 `ClaudeStackModelsField` 管理多模型列表，移除原 Opus / Sonnet / Haiku / Fable 四档独立输入框。
   - 列表变更时同步更新卡片 JSON：
     - `modelPicker`: `{ "replaceBuiltInOptions": true, "options": rows.map(row => ({ model: with1m(row), label: row.displayName || row.model })) }`（若列表为空则移除 `modelPicker`）。
     - `modelSettings`: 对每行配置了有效正整数 `autoCompactWindow` 的模型，写入 `modelSettings[with1m(row)].autoCompactWindow = row.autoCompactWindow`（保留该模型在 `modelSettings` 里的其他已有键；取消或清空阈值时仅删 `autoCompactWindow`，若对象为空则删该模型键）。
     - `env.ANTHROPIC_MODEL`: 自动同步为列表第一行的模型（带 `[1m]` 若勾选 1M）。
   - **旧卡片自动导入**：打开未保存 `meta.stackModels` 且无 `modelPicker` 的旧卡片时，按 `ANTHROPIC_MODEL` -> `OPUS` -> `SONNET` -> `HAIKU` -> `FABLE` 顺序提取去重后自动填充列表，并回读 `modelSettings` 中对应模型的 `autoCompactWindow`。

### 5.2 Claude 聚合设置与开启弹窗（需求 3）

1. **设备级设置（`settings.rs` & `types.ts`）**：
   - 新增：`claudeStackSubagentModel?: string`、`claudeStackSubagentModelForce?: boolean`（默认 `false`）、`claudeStackDisableForkSubagent?: boolean`（默认 `false`）。
   - 保存设置时若 Claude 处于聚合模式，后端自动触发一次 Claude 聚合契约重算与写入（`resync_claude_stack`），使修改立即写入 `~/.claude/settings.json`。
2. **后端聚合选项与契约生成（`mode/controller.rs`）**：
   - `stack_views` 对 `AppType::Claude` 填充 `subagent_models`：包含当前聚合所有成员（含默认卡片）的全部模型（`id` 为编码后的 `ccs-claude-<key>--<model>[1m]`，`displayName` 为 `<模型显示名>（<供应商名>）`）。
   - `claude_contract` 读取 3 个设备级设置：
     - 若 `claude_stack_subagent_model` 存在于当前已发布的聚合模型 ID 中，写入 `env.CLAUDE_CODE_SUBAGENT_MODEL`；
     - 若 `claude_stack_subagent_model_force == true`，写入 `env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE = "1"`；
     - 若 `claude_stack_disable_fork_subagent == true`，写入 `env.CLAUDE_CODE_FORK_SUBAGENT = "0"`。
3. **前端设置抽屉与开启弹窗**：
   - 新增 `ClaudeStackSubagentFields.tsx` 与 `ClaudeStackSettingsSheet.tsx`：包含「子代理模型」下拉框与两个独立开关（「强制指定子代理模型」「禁止 Fork 子代理」）。
   - `SwitchModePanel.tsx`：对 `app === "claude"` 传入 `onOpenStackSettings` 并挂载 `ClaudeStackSettingsSheet`。
   - `ModeDialog.tsx`：Claude 进入聚合模式弹窗传入 `claudeStackSubagent`，确认时一并保存设置并进入聚合模式。

### 5.3 Codex 聚合可选全部卡片的全部模型（需求 5）

1. **后端 `codex_direct.rs`**：
   - `stack_subagent_choices(members: &[Member])`（或接收完整成员列表含 `member.route == true`）：
     - 非默认成员：保持 `ccs-<key>/<slug>`；
     - 默认成员（第三方）：使用其目录中的实际 `slug`；
     - 默认成员（官方）：读取可用的官方模型目录（`codex_official_models` 本地缓存或自带列表），将可用模型的 `slug`、显示名与推理档位加入选项。
2. **前端 `SwitchModePanel.tsx` & `ModeDialog.tsx`**：
   - 移除 `(stack?.subagentModels ?? []).filter((model) => model.providerId !== routeId)` 中的过滤条件，让 Codex「子代理模型」与「自动审批模型」下拉均可选择全部聚合卡片的所有模型。

### 5.4 聚合模式下保留每模型与卡片配置（需求 7）

- **Claude（`mode/stack.rs` & `mode/controller.rs`）**：
  - `claude_models` 提取每张卡模型时，同时读取 `ClaudeStackModel.auto_compact_window` 与该模型在原卡 `settings_config.modelSettings` 中的配置对象。
  - `claude_contract` / 写入 `settings.json` 时：以默认卡片完整 `settings_config` 为底，保留默认卡片非冲突配置，叠加代理连接字段、聚合 `modelPicker`、聚合子代理 `env`，并将所有聚合卡片中每个模型的 `modelSettings`（含 `autoCompactWindow`）按编码后模型 ID `ccs-claude-<key>--<model>[1m]` 合并写入聚合 `settings.json` 的顶层 `modelSettings`。
- **Codex（`codex_direct.rs`）**：
  - 聚合写入 `config.toml` 时以默认卡片完整 `config.toml` 为底，保留默认卡片其他自定义配置，叠加代理路由、合并后的 `model_catalog_json` 与聚合子代理/自动审批配置。

## 6. 预计改动文件与符号清单

| 文件 | 改动职责 |
|------|----------|
| `src-tauri/src/provider.rs` & `src/types.ts` | 扩展 `ClaudeStackModel` (`auto_compact_window`) 与 `Settings`（3 个 Claude 聚合字段） |
| `src-tauri/src/settings.rs` & `commands/settings.rs` | 读写 Claude 聚合设置；保存时触发 Claude 聚合重同步 |
| `src-tauri/src/mode/stack.rs` | `StackModel` 携带单模型 `auto_compact_window` 与 `model_settings` |
| `src-tauri/src/mode/controller.rs` | `claude_contract` 写入聚合 `modelSettings` 与子代理 `env`；`stack_views` 返回 Claude `subagent_models`；支持全量底图写入 |
| `src-tauri/src/services/provider/codex_direct.rs` | `stack_subagent_choices` 补齐默认卡片（含官方与第三方）模型 |
| `src/components/providers/forms/ClaudeStackModelsField.tsx` | 增加 `autoCompactWindow` 输入列 |
| `src/components/providers/forms/ClaudeFormFields.tsx` & `ProviderForm.tsx` | 替换为多模型列表，同步生成 `modelPicker` / `modelSettings` / `ANTHROPIC_MODEL`，支持旧四档自动导入 |
| `src/components/providers/mode/ClaudeStackSubagentFields.tsx` & `ClaudeStackSettingsSheet.tsx` | 新建 Claude 聚合子代理字段与设置抽屉 |
| `src/components/providers/mode/SwitchModePanel.tsx` & `ModeDialog.tsx` | 接入 Claude 聚合设置入口与弹窗；放开 Codex 全成员模型选择 |
| `src/i18n/locales/zh.json` & `en.json` | 新增相关中英文文案 |

## 7. 兼容性与风险

- 旧版仅配了四档模型的 Claude 卡片打开编辑时自动导入列表，未重新编辑的旧卡片在后端 `claude_models` 仍兼容 `mapped_models` 回退读取。
- `CLAUDE_CODE_SUBAGENT_MODEL_FORCE="1"` 与 `CLAUDE_CODE_FORK_SUBAGENT="0"` 在关闭开关时需从聚合 `env` 中清理（或交由墓碑机制清为空串/删除），避免残留影响。

## 8. 验证方案

- `pnpm typecheck`
- `pnpm test:unit`
- `cargo check --manifest-path src-tauri/Cargo.toml`
- `cargo test --manifest-path src-tauri/Cargo.toml mode::`
- `cargo test --manifest-path src-tauri/Cargo.toml services::provider::codex_direct::`

## 9. 实施清单

- [x] 扩展 `ClaudeStackModel` 与 `Settings`（前后端类型与持久化），增加保存设置自动重同步 Claude 聚合逻辑。
- [x] 升级 `ClaudeStackModelsField.tsx` 与 `ClaudeFormFields.tsx`，实现多模型 `modelPicker` + `modelSettings` 配置与旧四档自动导入。
- [x] 实现后端 `mode/stack.rs` 与 `mode/controller.rs` 的单模型 `modelSettings` 聚合保留、Claude `subagent_models` 及 `CLAUDE_CODE_SUBAGENT_MODEL*` / `CLAUDE_CODE_FORK_SUBAGENT` 注入。
- [x] 新增 `ClaudeStackSubagentFields.tsx` 与 `ClaudeStackSettingsSheet.tsx`，接入 `SwitchModePanel.tsx` 与 `ModeDialog.tsx`。
- [x] 放开 Codex `stack_subagent_choices` 与前端过滤条件，支持选择全部聚合卡片的所有模型。
- [x] 更新 i18n 文案并运行全量 `pnpm typecheck`、`pnpm test:unit` 与 Rust 测试验证。
