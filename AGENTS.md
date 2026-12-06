# AGENTS.md

本文件是本仓库的项目级约束，适用于所有在本项目中工作的 AI Agent。

## 交流语言

- 与用户交流时**必须使用中文**，包括回复、方案说明、执行计划与结果总结。
- 代码、标识符、注释、日志以及仓库中已有的英文文档保持原有语言，不要为了统一语言而改动它们。

## Git 提交信息

- Git 提交信息（commit message）**必须使用中文撰写**。
- 保留 Conventional Commits 类型前缀（如 `feat`、`fix`、`docs`、`refactor`、`test`、`chore`），前缀后的描述使用中文。
- 示例：
  - `feat(presets): 新增 A6API 赞助商预设`
  - `fix(codex): 修复切换供应商后会话丢失的问题`
  - `docs: 更新中文使用说明`
- 提交正文（body）如需填写，同样使用中文。

## 项目速览

- 技术栈：Tauri 2（Rust 后端，代码位于 `src-tauri/`）+ React 18 + TypeScript + Vite（前端代码位于 `src/`）。
- 包管理器：`pnpm`。
- 常用校验命令：
  - `pnpm typecheck`：TypeScript 类型检查
  - `pnpm test:unit`：运行单元测试
  - `pnpm format:check`：检查代码格式
