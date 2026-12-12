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

## 本地编译与分发规范

- **成品形态**：仅编译 **Windows x64 MSI 安装包**（`pnpm tauri build --bundles msi`，在 PowerShell 执行策略受限时使用 `pnpm.cmd tauri build --bundles msi`），不打便携版或 NSIS 安装包。
- **版本号管理**：每次编译前必须先递增版本号（默认递增补丁号，如 `4.0.48` -> `4.0.49`），同步更新 `package.json`、`src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.toml`。
- **签名与配套文件**：默认不进行代码签名；成品整理至 `release/v<版本号>/`（如 `release/v4.0.49/CC-Switch-Mine-v4.0.49-Windows.msi`），并附带 `SHA256SUMS.txt`、`LICENSE` 与简短中文 `使用说明.txt`。`release/` 目录仅保留最新版，整理完新版本后清理旧版本目录。
- **编译前检查**：默认跳过编译前质量检查（不运行 `pnpm typecheck` 与 `pnpm test:unit`），直接执行编译打包。
- **任务收尾发布确认**：每次开发或修复任务结束后，必须主动询问用户是否执行“编译 MSI、清理旧版 `release/`（只保留最新版）、Git 提交推送并发布 GitHub Release”这一系列发布操作。

## 工程资料与任务归档体系

本工程使用两套互补的本地文档目录，分别承载**长期稳定知识**与**单次开发任务过程记录**：

### 1. 工程长期知识库（`docs/knowledge/`）

- 优先检索 `docs/knowledge/CATALOG.md` 定位相关功能、模块、接口契约与架构决策，再定向核对源码，避免盲扫工程。
- 规范与维护规则见 `docs/knowledge/README.md`；状态机（`verified` / `draft` / `stale` / `deprecated`）与事实优先级遵循“实测证据 > 源码与配置 > 已核验文档 > 草稿与推测”。
- 当接口、状态机、关键契约或架构决策发生变化时，可在任务结束后按需使用 `project-docs` 同步更新或将过时文档标为 `stale`。

### 2. 任务过程归档（`TaskList/`）

- 每次正式开发或调试排错任务统一在 `TaskList/YYYYMMDD-XX-任务简述/` 下留档：
  - **开发任务（`dev-task-save`）**：
    - `01_详细需求.md`：只记录用户原始需求、整体目标、业务边界与验收标准，不包含代码修改方案与实现方式。
    - `02_技术设计方案/`：独立子文件夹存放获批的技术设计方案文档（默认 1 份，按需拆分时最多 3 份）。
  - **调试排错任务（`debug-task-save`）**：
    - `01_问题现象与复现.md`：只记录原始反馈、客观现象、复现路径、脱敏实测证据与已确认事实，不写猜测性代码修复方案。
    - `02_诊断与修复方案/`：独立子文件夹按轮次存放诊断方案与证据分析（`01_诊断方案_R1.md` …）及根因锁定后的 `NN_最终修复方案.md`；大体积脱敏日志/抓包按需存入同级 `evidence/`。
- `TaskList/` 属于历史任务过程记录，若与当前源码或已核验知识文档冲突，以当前源码和实测为准。
