# 指定 CLI 副本升级

## 方案基线与需求引用

2026-12-19，main 800d8e70b。[需求](../01_详细需求.md) 第 1 项。与模型任务无文件或执行依赖，可并行实施。上游 farion1231/cc-switch 2e51075bd、94ce2d697，参照当前 0b7e5cba5 的 plan_selected_tool_update_for_version 和 matching_tool_update_plan。

## 已确认的决定

| 事项 | 边界 |
|---|---|
| 上游同步 | 只适配用户选定一个本机副本升级的闭环，不整体移植管理页面 |
| 兼容 | 沿用现有工具集、默认升级、批量升级、安装、卸载、WSL 和托管保护 |

## 背景、目标与非目标

当前展开多安装只展示路径。要能选中非 PATH 默认副本，在默认副本已最新或不可管理时也能独立操作。无需新增安装入口、卸载能力、多源查询、切换默认安装、版本选择器或任意命令接口。

## 现状与关键约束

- src/components/apps/AppsPage.tsx 的 ToolRow、conflictList 使用概览或诊断。src/components/apps/useToolManagement.ts 的 handleRunToolAction、pendingUpgrades 和 executeRun 负责占用、确认、执行、刷新，既有探测失败降级及版本不变判定针对默认安装。
- src-tauri/src/commands/misc.rs 的 probe_tool_installations 与 run_tool_lifecycle_action 分离。tool_lifecycle_command.rs 的 resolve_update_command 取默认安装，Static 可能落到另一处。tool_uninstall.rs 的 npm_prefix 通过包清单及目标或 shim 校验归属。tool_node_requirement.rs 的 ensure_update_node 当前检查默认处。
- docs/knowledge/features/vscode-cli-discovery-and-terminal-launch.md 与 upstream-incremental-sync.md 的历史缺口本轮局部补齐，托管边界不变，未发现已核验契约冲突。

## 设计决策与预计改动文件、符号

1. 在上述 misc.rs 的 ToolInstallationReport 增加按副本生成的计划集合，src/lib/api/settings.ts 对齐可选字段及 runToolLifecycleAction 的可选 updatePlan。沿用上游 ToolUpdatePlan 的 tool、path、real_path、version、source、command（展示、比对），必要时记录原安装来源。仅显式选定副本传此参数。拒绝与非 update、卸载计划、多工具、不同工具混用。
2. tool_lifecycle_command.rs 按当前枚举生成计划。复用 tool_uninstall.rs 已验证的 npm_prefix、管理器查找和原生判断（仅最小可见性或共享调整），已核验 npm 包用对应 npm、显式全局 --prefix 指定安装根，包括自定义 prefix。沿用现有批处理/Unix 引用、包名白名单和编码。对 Scoop、Codex 独立安装、原生自更新、Homebrew 等仅复用能确认归属且定向的命令。没有可靠归属或需静态兜底者不生成计划，不能链到其他包管理器。排除 VS Code 和桌面托管来源、相关路径和真实路径、WSL、未识别安装、无法安全定位的预发布通道。无意改变原有默认修复流程。
3. 在 misc.rs 原 TOOL_LIFECYCLE 队列锁内重枚举、核对新生成的完整计划，只执行后端当次生成的命令。目标变化或匹配失败明确报错，不回退。tool_node_requirement.rs 对指定 npm 使用对应管理器使用的 Node 做已有检查，禁止按前端传入路径启动进程，其他指定渠道不受默认 Node 限制。保留脚本错误处理、进度与清理。
4. AppsPage.tsx 在展开多副本列表提供逐行升级入口。useToolManagement.ts 以现有 probeToolInstallations 获取精确计划，复用 src/components/settings/ToolUpgradeConfirmDialog.tsx 显示所选路径、版本、来源与命令，文案沿用本地中文资源。不可管理项禁用或明确提示。显式路径在探测失败、计划缺失时停止。复用忙状态、取消和队列，防双击，在 executeRun 刷新后按选中路径验证是否可运行、版本是否改变，不以 PATH 默认结果判断，失踪或无法确认时明确提示。
5. 扩充 tests/components/AppsPage.upgrades.test.tsx、必要时 tests/hooks/useToolManagement.recovery.test.ts，以及 Rust 对应模块测试。不得弱化既有断言。涉及文件、环境和设置一律 TestHome、#[serial]，不调用真实升级。

## 兼容性与风险

以 Windows x64 为主，保留条件编译逻辑。现有渠道无法验证的副本需手动管理。脚本执行与文件系统变化无法完全原子化，锁内紧邻执行复核，禁止执行外部传入命令。无持久化变化，可独立撤回本组差异。

## 验证方案

- 步骤 4 由执行者运行相关 Rust 与 Vitest 回归及 git diff --check，主代理在两组完成后统一运行 pnpm.cmd typecheck、pnpm.cmd test:unit（进程 PATH 加入 Git Bash）、cargo test --manifest-path src-tauri/Cargo.toml 与 git diff --check。不打包。
- 步骤 5 在 Windows 通过隔离临时双副本、模拟 IPC 的组件交互验证选择第二份、确认与取消、主版本未变、失效和托管拒绝。核对实际生成的命令及前端调用参数，尽可能用假管理器记录目标。不得更新真实安装，说明模拟边界。

## 实施清单

- [x] 计划生成、归属与路径校验、锁内复核和 Node 检查。
- [x] 可选 IPC、逐行入口、确认与刷新结果。
- [x] 保护边界、回归用例与验证命令。

自检覆盖变更范围、复用、并发与验证。无新依赖，无独立管理状态。

## R1 修订（2026-12-19，独立质量复核）

原第 2 项借用默认升级的 Scoop 应用名解析。复核发现同名残留 .shim 或跨根目标也可能被接受，即使锁内重算仍可能选错安装。保留既有默认升级行为，限定修改 tool_lifecycle_command.rs 的指定副本分支及其测试。

- [x] 区分 Scoop 的启动器与目标。枚举记录 real 是入口 .exe 自身的规范路径，.shim 指向另一文件，不能直接比较两者相等。核验当前用户配置的 Scoop 根（SCOOP 或用户目录下 scoop）、shims 中的工具入口及同级管理器、apps 下当前包的同名目标。核验目标确实存在、路径未越出所属包、应用名安全，无法证明时不提供该计划，不退回其他渠道。将规范目标路径纳入原计划 real_path 比对，避免 current 切换后继续执行。
- [x] 在 TestHome 与 serial 隔离下，验证同根、残留、跨根、目标消失，保持默认升级原有断言。再次执行定向和全量测试、独立复核和离线效果验证。未实际升级 Scoop。
