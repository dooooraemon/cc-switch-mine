# 技术设计方案 02：Claude 卡片表单与聚合设置增强

## 1. 方案基线与需求引用

- **制定日期**：2026-12-07
- **需求来源**：[../01_详细需求.md](../01_详细需求.md)（对应需求 1、需求 2、需求 3、需求 7 前端部分、需求 8）
- **前置依赖**：依赖 [01_Claude路由模式修复与后端能力改造.md](./01_Claude路由模式修复与后端能力改造.md) 已确定的前后端字段契约：
  - 全局设置：`settings.claudeStackSubagentReasoningEffort?: ClaudeSubagentReasoningEffort`
  - 卡片元数据：`meta.claudeSubagentReasoningEffort?: ClaudeSubagentReasoningEffort`
  - 枚举值：`"off" | "low" | "medium" | "high" | "xhigh" | "max"`（缺省/未选表示跟随默认）

## 2. 已确认的决定

| 决策项 | 确认结论 |
|---|---|
| 需求 1 自动压缩阈值步进 | 移除 `step={1000}` 限制，改为 `step={1}`，允许输入任意正整数（留空表示不配置） |
| 需求 2 自动压缩阈值默认值与切换规则 | 未勾选 1M 默认值 `170000`，勾选 1M 默认值 `850000`；手动添加行、批量勾选添加行时按 1M 状态自动填入默认值；切换行内 1M 勾选时，仅当当前值为 `undefined` 或等于另一档默认值（`170000`/`850000`）才自动切换，用户自定义的任意其他整数保留不覆盖 |
| 需求 3 Claude 卡片子代理配置区 | 在 `ClaudeFormFields` 的模型列表下方新增完整子代理配置区：子代理模型（下拉从当前模型列表选择 + 支持自定义输入/跟随主模型，读写 `env.CLAUDE_CODE_SUBAGENT_MODEL`）、强制指定子代理模型开关（读写 `env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE="1"`）、禁止 Fork 子代理开关（读写 `env.CLAUDE_CODE_FORK_SUBAGENT="0"`） |
| 需求 7 子代理思考强度 UI | 在聚合设置（`ClaudeStackSubagentFields`）与 Claude 卡片子代理配置区均新增「子代理思考强度」下拉选项（跟随默认 / 关闭思考 / low / medium / high / xhigh / max），卡片侧标注“仅路由/聚合模式生效，直连不生效” |
| 需求 8 `skipWebFetchPreflight` 快捷勾选 | 在 `CommonConfigEditor` 顶部 `QUICK_TOGGLES` 旁新增 `skipWebFetchPreflight` 复选框及帮助提示，勾选写顶层 `"skipWebFetchPreflight": true`，取消勾选删除该顶层键 |

## 3. 背景、目标与非目标

### 背景与目标

1. 修复 `ClaudeStackModelsField` 中自动压缩阈值输入框因 `min={1} step={1000}` 导致 HTML5 表单校验仅允许 `1 + 1000*k`（如 `999001`）的缺陷（需求 1）。
2. 让新增模型行与切换 `1M` 勾选自动带出合理的自动压缩阈值默认值（`170000` / `850000`），同时尊重用户自定义整数不被误覆盖（需求 2）。
3. 在 Claude 卡片表单（`classic` 与 `stack` 两种布局）补齐完整子代理配置区（模型 + 强制指定 + 禁止 Fork + 思考强度），并在聚合设置（抽屉与开启聚合弹窗）补齐子代理思考强度选择（需求 3 & 需求 7）。
4. 在 Claude 卡片 JSON 配置框上方的快捷开关栏新增 `skipWebFetchPreflight` 选项，方便一键切换顶层开关（需求 8）。

### 非目标

- 不改动 Codex / Antigravity / Claude Desktop 表单组件。
- 不在前端强行改写老卡片已保存的 `autoCompactWindow`（仅在新增模型行或用户切换 1M 勾选时应用默认值）。

## 4. 现状与关键约束（基于源码证据）

1. **自动压缩阈值输入与默认值（需求 1、2）**：
   - `src/components/providers/forms/ClaudeStackModelsField.tsx`：
     - `createClaudeStackModelRow` 当前返回 `{ model: "", ...seed, rowId }`，未赋予默认 `autoCompactWindow`。
     - `applyFetchedModels` 批量添加模型时调用 `createClaudeStackModelRow({ model: id })`，也未填默认阈值。
     - `<Input type="number" min={1} step={1000} ... />` 触发 HTML5 步进约束 `1 + 1000n`。
     - 1M `Checkbox` 的 `onCheckedChange` 仅更新 `model` 与 `oneM`，未联动 `autoCompactWindow`。
   - `src/components/providers/forms/ProviderForm.tsx` 的 `syncClaudeConfigFromStackRows` 已能在 `rows` 变更时自动将每行 `autoCompactWindow` 同步写入 `settingsConfig.modelSettings.<id>.autoCompactWindow`。
2. **Claude 卡片子代理配置与思考强度（需求 3、7）**：
   - `src/components/providers/forms/ClaudeFormFields.tsx` 当前在 `classic` 和 `stack` 两种布局下均渲染 `ClaudeStackModelsField`，但没有任何子代理配置 UI（`subagentModel` prop 虽存在但未渲染）。
   - `src/components/providers/mode/ClaudeStackSubagentFields.tsx` 已实现聚合模式的子代理模型、强制指定（`CLAUDE_CODE_SUBAGENT_MODEL_FORCE`）、禁止 Fork（`CLAUDE_CODE_FORK_SUBAGENT`）控件，并被 `ClaudeStackSettingsSheet.tsx` 与 `ModeDialog.tsx` + `SwitchModePanel.tsx` 共用。
   - `src/types.ts` 定义了 `Settings` 与 `ProviderMeta` 类型。
3. **`skipWebFetchPreflight` 快捷开关（需求 8）**：
   - `src/components/providers/forms/CommonConfigEditor.tsx` 通过 `QUICK_TOGGLES` 数组统一渲染 5 个快捷勾选框及 `<HelpTip>`，并实时解析/回写 `localValue` JSON 字符串。
   - 国际化文案集中维护在 `src/i18n/locales/zh.json`。

## 5. 设计决策与冲突说明

### 5.1 自动压缩阈值常量与默认值联动（`ClaudeStackModelsField.tsx`）

- 导出常量与纯函数（便于单测与复用）：
  - `DEFAULT_AUTO_COMPACT_WINDOW = 170000`
  - `DEFAULT_ONE_M_AUTO_COMPACT_WINDOW = 850000`
  - `defaultAutoCompactWindow(oneM: boolean): number` -> `oneM ? 850000 : 170000`
  - `resolveAutoCompactWindowOnOneMToggle(current: number | undefined, nextOneM: boolean): number | undefined`：
    - 若 `current === undefined` 或 `current === DEFAULT_AUTO_COMPACT_WINDOW` 或 `current === DEFAULT_ONE_M_AUTO_COMPACT_WINDOW`，返回 `defaultAutoCompactWindow(nextOneM)`；
    - 否则返回 `current`（保留用户自定义整数）。
- 交互细节：
  - 将输入框改为 `<Input type="number" min={1} step={1} ... />`；
  - 点击「手动添加」创建新行时，自动填入 `autoCompactWindow: defaultAutoCompactWindow(false)`（即 `170000`）；
  - 从「拉取模型」弹窗批量勾选新增模型时，若模型名本身带 `[1m]`/`[1M]` 则按 `oneM = true` 填 `850000`，否则填 `170000`；
  - 已有卡片打开回显时（`claudeModelsFromConfig` / `initialClaudeStackRows`）严格尊重已保存的值（若旧卡片原本为空则保持空，不悄悄把表单标脏），仅当用户主动新增行或切换 `1M` 勾选时按规则填入/更新默认值；
  - 切换 `1M` 勾选时同时更新 `{ model: stripClaudeOneMMarker(row.model), oneM: nextOneM, autoCompactWindow: resolveAutoCompactWindowOnOneMToggle(row.autoCompactWindow, nextOneM) }`。

### 5.2 Claude 卡片完整子代理配置区（需求 3 & 7）

- 提取共享的思考强度选项常量（如 `CLAUDE_SUBAGENT_EFFORT_OPTIONS`: `follow_default` / `off` / `low` / `medium` / `high` / `xhigh` / `max`），供聚合设置与卡片子代理区复用。
- 在 `ClaudeFormFields.tsx` 中，紧跟 `ClaudeStackModelsField` 下方（`classic` 和 `stack` 布局共享同一个 `subagentSection` 片段，仅对非官方卡展示）新增「子代理配置」区块：
  - **子代理模型**：
    - 选项来源为当前卡片 `stackModelRows` 中的有效模型（显示名称 + 带 `[1m]` 标记的模型 ID）+「跟随主模型」哨兵项；同时兼容 JSON 中手工填写了不在列表里的模型 ID（展示为当前值条目，避免丢失）。
    - 变更时同步更新底部 `settingsConfig.env.CLAUDE_CODE_SUBAGENT_MODEL`（选跟随主模型则删除该键）。
  - **强制指定子代理模型**：
    - 复选框/开关，读写 `settingsConfig.env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE`（开启写 `"1"`，关闭删除该键）。
  - **禁止 Fork 子代理**：
    - 复选框/开关，读写 `settingsConfig.env.CLAUDE_CODE_FORK_SUBAGENT`（开启写 `"0"`，关闭删除该键）。
  - **子代理思考强度**：
    - 下拉选择器，绑定到表单状态 `claudeSubagentReasoningEffort`，提交时写入 `payload.meta.claudeSubagentReasoningEffort`（选「跟随默认」时置 `undefined` 删除）。
    - 附带说明提示：「仅在路由或聚合模式下由本地代理生效；直连模式不生效。」
- **与底部 JSON 双向同步**：
  - `ProviderForm.tsx` 通过已监听的 `claudeSettingsConfig` 实时派生 `subagentModel`、`forceSubagentModel`、`disableForkSubagent` 三个值（用户在底部 JSON 编辑器直接修改 `env.CLAUDE_CODE_SUBAGENT_MODEL` / `CLAUDE_CODE_SUBAGENT_MODEL_FORCE` / `CLAUDE_CODE_FORK_SUBAGENT` 时，上方子代理控件立即同步更新；操作上方控件时也立即更新 `settingsConfig`）。

### 5.3 聚合设置补齐子代理思考强度（需求 7）

- `src/types.ts`：`Settings` 新增 `claudeStackSubagentReasoningEffort?: string`，`ProviderMeta` 新增 `claudeSubagentReasoningEffort?: string`。
- `src/components/providers/mode/ClaudeStackSubagentFields.tsx`：
  - `ClaudeStackSubagentValue` 新增 `reasoningEffort?: string`；
  - `claudeStackSubagentSettings` / `claudeStackSubagentValue` / `sameClaudeStackSubagent` 同步读写与比对 `claudeStackSubagentReasoningEffort`；
  - 在「子代理模型」下方（或「禁止 Fork 子代理」下方）新增「子代理思考强度」下拉选择器（跟随默认 / 关闭思考 / low / medium / high / xhigh / max），自动同时生效于 `ClaudeStackSettingsSheet` 与 `ModeDialog`（通过 `SwitchModePanel` 已有接线）。

### 5.4 `CommonConfigEditor` 新增 `skipWebFetchPreflight` 快捷勾选（需求 8）

- 在 `src/components/providers/forms/CommonConfigEditor.tsx`：
  - `QUICK_TOGGLES` 末尾追加 `"skipWebFetchPreflight"`；
  - `toggleStates` 读取 `config?.skipWebFetchPreflight === true`；
  - `handleToggle` 中处理 `case "skipWebFetchPreflight"`：勾选写 `config.skipWebFetchPreflight = true`，取消勾选执行 `delete config.skipWebFetchPreflight`；
  - 在 `src/i18n/locales/zh.json` 的 `claudeConfig` 下补充 `skipWebFetchPreflight` 与 `skipWebFetchPreflightHelp` 中文文案。

### 冲突说明

- 本子方案无既有 `verified` 文档冲突。

## 6. 预计改动文件与符号清单

| 文件路径 | 修改职责 | 不可破坏的既有行为 |
|---|---|---|
| `src/types.ts` | `Settings` 新增 `claudeStackSubagentReasoningEffort`，`ProviderMeta` 新增 `claudeSubagentReasoningEffort` | 其余字段类型完全不变 |
| `src/components/providers/forms/ClaudeStackModelsField.tsx` | 改 `step={1}`；导出 `DEFAULT_AUTO_COMPACT_WINDOW` / `DEFAULT_ONE_M_AUTO_COMPACT_WINDOW` / `resolveAutoCompactWindowOnOneMToggle`；新增行与切换 1M 自动填入/更新默认值 | 模型去重、1M 标记解析、删除行、上游模型拉取弹窗保持不变 |
| `src/components/providers/forms/ClaudeFormFields.tsx` | 接收卡片子代理配置 props 并在 `classic` / `stack` 布局模型列表下方渲染完整子代理配置区（模型、强制指定、禁 Fork、思考强度） | 现有连接区、上游格式、模型列表与高级折叠区布局不受影响 |
| `src/components/providers/forms/ProviderForm.tsx` | 派生并回写卡片子代理 3 个 `env` 字段，管理 `claudeSubagentReasoningEffort` 状态并写入 `nextMeta` | 表单提交、验证、预设切换、模型列表 JSON 同步保持不变 |
| `src/components/providers/mode/ClaudeStackSubagentFields.tsx` | 扩展 `ClaudeStackSubagentValue` 及 UI，新增子代理思考强度选择器 | 现有 `ClaudeStackSettingsSheet`、`ModeDialog`、`SwitchModePanel` 接线无缝兼容 |
| `src/components/providers/forms/CommonConfigEditor.tsx` | `QUICK_TOGGLES`、`toggleStates`、`handleToggle` 新增 `skipWebFetchPreflight` | 现有 5 个快捷勾选开关、合并实时配置按钮与 JSON 编辑器同步保持不变 |
| `src/i18n/locales/zh.json` | 补充 `skipWebFetchPreflight`、卡片子代理配置与子代理思考强度相关中文文案 | 不改动既有 i18n 键名 |

## 7. 兼容性与风险

- **已有卡片向后兼容**：打开旧卡片时不自动修改已保存的 `autoCompactWindow`（不造成误判脏表单）；仅在新增模型行或用户切换 `1M` 时自动填默认值。
- **JSON 非法时容错**：用户在底部 JSON 编辑器输入半截非法 JSON 时，子代理配置区与快捷开关安全降级不崩溃。
- **自定义子代理模型值兼容**：若用户直接在 JSON 中写了不在当前模型列表里的 `CLAUDE_CODE_SUBAGENT_MODEL`，下拉框保留该自定义值选项，不会在打开表单时被清空。

## 8. 验证方案

1. **类型检查**：`pnpm typecheck`
2. **前端单元测试**：
   - `pnpm test:unit tests/components/CommonConfigEditor.test.tsx`
   - `pnpm test:unit tests/components/ClaudeFormFields.test.tsx`
   - `pnpm test:unit tests/components/ProviderForm.stackModels.test.tsx`
   - `pnpm test:unit tests/components/SwitchModePanel.test.tsx`
3. **新增测试用例**：
   - `ClaudeStackModelsField`：验证 `step="1"` 允许任意正整数（如 `123456`）；手动添加/批量添加自动填入 `170000`；勾选 1M 切为 `850000`、取消 1M 切回 `170000`；手动改为 `250000` 后再切换 1M 保持 `250000` 不被覆盖；
   - `CommonConfigEditor`：勾选 `skipWebFetchPreflight` 写入顶层 `"skipWebFetchPreflight": true`，取消勾选删除该键，JSON 外部变更反向同步勾选态；
   - `ProviderForm` / `ClaudeFormFields`：操作卡片子代理模型、强制指定开关、禁 Fork 开关同步更新 JSON，选择子代理思考强度提交至 `meta.claudeSubagentReasoningEffort`；
   - `ClaudeStackSubagentFields`：选择思考强度正确产出 `claudeStackSubagentReasoningEffort` 配置补丁。

## 9. 实施清单

- [x] 更新 `src/types.ts` 添加 `claudeStackSubagentReasoningEffort` 与 `claudeSubagentReasoningEffort` 类型
- [x] 修改 `src/components/providers/forms/ClaudeStackModelsField.tsx` 修复 `step={1}` 并实现 1M 默认自动压缩阈值填充与非覆盖切换逻辑
- [x] 修改 `src/components/providers/mode/ClaudeStackSubagentFields.tsx` 新增子代理思考强度选择器与状态工具函数
- [x] 修改 `src/components/providers/forms/ClaudeFormFields.tsx` 与 `src/components/providers/forms/ProviderForm.tsx` 新增 Claude 卡片完整子代理配置区（含思考强度）并与底部 JSON 双向同步
- [x] 修改 `src/components/providers/forms/CommonConfigEditor.tsx` 新增 `skipWebFetchPreflight` 顶层快捷勾选
- [x] 补齐 `src/i18n/locales/zh.json` 对应文案
- [x] 补充单元测试并执行 `pnpm typecheck` 与相关 `pnpm test:unit` 用例验证通过
