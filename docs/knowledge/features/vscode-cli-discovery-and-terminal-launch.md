---
id: "FEATURE-VSCODE-CLI-DISCOVERY"
title: "VS Code / Insiders 插件与内置 Copilot 运行时 CLI 识别、托管保护与终端自动定位"
document_type: "feature"
status: "draft"
targets:
  - "ALL"
keywords:
  - "VS Code"
  - "VS Code Insiders"
  - "vscode_cli"
  - "copilot-runtime"
  - "copilot-shim"
  - "claude"
  - "codex"
  - "copilot"
  - "source=vscode"
  - "UpdateCommand::Unmanaged"
  - "TerminalExecutableResolution"
  - "CC_SWITCH_CLI_BIN"
  - "CC_SWITCH_TEST_VSCODE_DIRS"
  - "is_vscode_managed_path"
source_files:
  - "src-tauri/src/vscode_cli.rs"
  - "src-tauri/src/lib.rs"
  - "src-tauri/src/commands/misc.rs"
  - "src-tauri/src/commands/tool_discovery.rs"
  - "src-tauri/src/commands/tool_version.rs"
  - "src-tauri/src/commands/tool_lifecycle_command.rs"
  - "src-tauri/src/commands/tool_uninstall.rs"
  - "src-tauri/src/commands/tool_node_requirement.rs"
  - "src-tauri/src/commands/tool_process.rs"
  - "src-tauri/src/commands/terminal_launch.rs"
  - "src-tauri/src/codex_config.rs"
  - "src/components/apps/AppsPage.tsx"
  - "src/components/settings/ToolInstallRow.tsx"
  - "src/components/apps/useToolManagement.ts"
  - "src/components/apps/ToolUninstallConfirmDialog.tsx"
  - "src/i18n/locales/zh.json"
entry_symbols:
  - "VsCodeEdition"
  - "VsCodeCliKind"
  - "VsCodeCliCandidate"
  - "discover_vscode_cli_candidates"
  - "discover_runnable_vscode_cli"
  - "has_vscode_headless_copilot_runtime"
  - "is_vscode_managed_path"
  - "infer_install_source"
  - "is_vscode_copilot_shim"
  - "locate_tool_installations"
  - "enumerate_tool_installations"
  - "default_install"
  - "has_path_default_tool"
  - "locate_non_path_default_tool"
  - "probe_vscode_tool_version"
  - "resolve_update_command"
  - "competing_installs"
  - "plan_and_removals"
  - "update_node_version"
  - "codex_cli_candidates"
  - "open_provider_terminal"
  - "ProviderLaunch.apply_resolved_executable"
  - "resolve_terminal_executable"
  - "SOURCE_LABEL"
  - "ToolInstallRow"
  - "useToolManagement"
  - "ToolUninstallConfirmDialog"
related_documents:
  - "../CATALOG.md"
  - "./upstream-incremental-sync.md"
last_verified: "2026-12-19"
source_revision: "unavailable"
verified_by: "project-docs 后台增量同步"
verification_scope: "2026-12-19 仅增量静态核对；测试结论引用任务归档，未重跑或进行实机验证"
invalidated_by:
  - "src-tauri/src/vscode_cli.rs"
  - "src-tauri/src/commands/tool_discovery.rs"
  - "src-tauri/src/commands/tool_version.rs"
  - "src-tauri/src/commands/tool_lifecycle_command.rs"
  - "src-tauri/src/commands/tool_uninstall.rs"
  - "src-tauri/src/commands/tool_node_requirement.rs"
  - "src-tauri/src/codex_config.rs"
  - "src-tauri/src/commands/terminal_launch.rs"
  - "src/components/apps/AppsPage.tsx"
  - "src/components/settings/ToolInstallRow.tsx"
  - "src/components/apps/useToolManagement.ts"
  - "src/components/apps/ToolUninstallConfirmDialog.tsx"
---

# VS Code / Insiders 插件与内置 Copilot 运行时 CLI 识别、托管保护与终端自动定位

## 1. 一句话结论

由 `src-tauri/src/vscode_cli.rs` 统一探测本机官方 VS Code / VS Code Insiders 扩展目录附带的可运行 CLI（`claude`、`codex`、`copilot`）以及 VS Code 内置无头 `copilot-runtime`，将其以 `source == "vscode"` 接入「应用」页检测、内部 CLI 调用与供应商卡片「打开终端」自动定位链路；同时保持独立安装最高优先级、严格过滤 `copilot-shim` 占位器、阻断对 VS Code 目录的升级覆写与卸载删除，并在仅检测到无头 Copilot 运行时时拦截空终端启动并给出安装独立 CLI 的明确引导。

## 2. 目标与边界

### 2.1 功能目标
- 识别官方 VS Code Stable 与 VS Code Insiders 扩展目录中的原生 CLI（`anthropic.claude-code-*`、`openai.chatgpt-*`、`github.copilot-chat-*` / `github.copilot-*`），支持读取真实 `--version` 与来源标识 `VS Code`。
- 当扩展目录不存在可独立运行的 Copilot CLI 时，识别 VS Code / Insiders 安装目录内置的无头运行时 `copilot-runtime`（含提交哈希子目录 `<root>/<commit_hash>/resources/app` 布局），提取版本号并在「应用」页标为已安装。
- 全链路维持**独立安装优先于 VS Code 托管安装**；多安装并存时，非 PATH 默认的 VS Code 安装不触发安装冲突或多余升级确认弹窗。
- 当系统 PATH 无独立 CLI 时，内部工具执行（`tool_process`、`codex_config`）与供应商卡片「打开终端」（`claude`、`codex` 及可运行扩展 `copilot`）可自动定位并执行对应可执行文件。
- 仅存在 VS Code 托管安装时，禁止执行 npm / 自升级覆盖或删除 VS Code 插件与程序文件，并在界面「⋯」菜单提供「安装独立 CLI」入口。

### 2.2 非目标（不负责内容）
- 不扫描 Cursor、Windsurf、Trae、VSCodium 或 VS Code Exploration 等第三方或探索版分支编辑器目录。
- 不修改、覆盖、升级或删除 VS Code 扩展目录或程序目录中的任何文件。
- 不将 VS Code `bin/copilot-shim/` 与 `globalStorage/github.copilot-chat/copilotCli/` 占位器识别为可用 CLI，也不把无头 `copilot-runtime` 强行作为交互式终端命令启动。
- 不改变 `agy`、WSL 工具以及 Codex 桌面版 `#8468`（仅内部命令与模型目录兜底、不进入「应用」页安装枚举）的既有语义。

## 3. 适用范围与平台差异

| 目标/环境 | 配置/条件 | 是否支持 | 入口符号 | 主要差异 | 依据 | 验证状态 |
|---|---|---|---|---|---|---|
| Windows（原生） | `claude` / `codex` / `copilot`；无 WSL 覆盖目录 | 是 | `collect_platform_vscode_install_roots`、`read_windows_pe_file_version`、`apply_resolved_executable` | 依次从 `effective_path_string`、卸载注册表（`HKCU`/`HKLM`/`WOW6432Node`）与默认目录收集安装根；支持 `<commit_hash>/resources/app`；`copilot-runtime` 优先读取 PE `VS_FIXEDFILEINFO` 版本；终端经 `CC_SWITCH_CLI_BIN` 环境变量中转执行 | `src-tauri/src/vscode_cli.rs`、`src-tauri/src/commands/terminal_launch.rs` | 仅静态核对 |
| macOS | `claude` / `codex` / `copilot` | 是 | `collect_platform_vscode_install_roots`、`unix_launch_command_in` | 安装根覆盖 `/Applications` 与 `~/Applications` 的 `Visual Studio Code*.app/Contents`；支持 `Resources/app`；`copilot-runtime` 使用 `package.json` 版本回退；终端经 `program_override` + `user_shell_word` 转义 | `src-tauri/src/vscode_cli.rs`、`src-tauri/src/commands/terminal_launch.rs` | 仅静态核对 |
| Linux | `claude` / `codex` / `copilot` | 是 | `collect_platform_vscode_install_roots`、`unix_launch_command_in` | 从 `PATH` 中 `code` / `code-insiders` 的 `canonicalize` 真身推导安装根，并兜底 `/usr/share/code*`、`/opt/visual-studio-code*`；终端经 `program_override` 转义 | `src-tauri/src/vscode_cli.rs`、`src-tauri/src/commands/terminal_launch.rs` | 仅静态核对 |
| Windows + WSL | 工具配置目录指向 `\\wsl$\` / `\\wsl.localhost\` | 不走 VS Code 宿主探测 | `probe_local_version`、`plan_command_for`、`candidates` | 保持既有 WSL 发行版内探测、升级与卸载链路，不将宿主机 VS Code 安装混入 WSL 视图 | `src-tauri/src/commands/tool_version.rs`、`src-tauri/src/commands/tool_uninstall.rs` | 仅静态核对 |

## 4. 端到端执行链路

1. **VS Code 候选探测（`src-tauri/src/vscode_cli.rs`）**
   - `discover_vscode_cli_candidates(tool)` 仅受理 `"claude"`、`"codex"`、`"copilot"`；非目标工具直接返回空列表。
   - **扩展目录探测**：仅扫描基于 `crate::config::get_home_dir()` 的 `.vscode/extensions`（`VsCodeEdition::Stable`）与 `.vscode-insiders/extensions`（`VsCodeEdition::Insiders`）。读取同级 `.obsolete`（大小上限 `MAX_OBSOLETE_BYTES = 1 MiB`），跳过值为 `true` 的已废弃扩展目录（Windows 忽略 ASCII 大小写）。
   - **扩展前缀与二进制布局**：
     - `claude`：前缀 `anthropic.claude-code-`，相对路径为 `resources/native-binary/claude.exe`（Windows）或 `resources/native-binary/claude`（Unix）。
     - `codex`：前缀 `openai.chatgpt-`，按当前目标 OS/架构探测 `bin/<os>-<arch>/codex(.exe)` 并回退 `bin/codex(.exe)`。
     - `copilot`（第一优先级）：长前缀优先匹配 `github.copilot-chat-`、`github.copilot-`，且 `parse_extension_dir_version` 要求数字版本段非空（排除 `github.copilot-labs-*` 等非目标扩展）；相对路径探测 `bin/<os>-<arch>/copilot(.exe)`、`resources/native-binary/copilot(.exe)`、`bin/copilot(.exe)`，并通过 `is_copilot_placeholder_binary` 剔除含 `copilot-shim`、`copilot-runtime`、`copilot-launcher` 的占位器。
   - **排序与去重**：同一 `VsCodeEdition` 内按 `(数字版本元组降序, modified 降序, 目录名降序)` 仅取最优 1 处；跨版式按 `(数字版本元组降序, Stable 优先于 Insiders)` 排序，并按 `canonicalize` 真身去重。
   - **内置 `copilot-runtime` 回退（第二优先级）**：仅当 `tool == "copilot"` 且扩展目录未命中任何 `VsCodeCliKind::Cli` 时，才扫描 `vscode_install_roots()`；每个 `VsCodeEdition` 最多取 1 处，按 `Stable` 优先排序。
     - `resolve_vscode_app_dirs` 依次检查 `<root>/resources/app`、`<root>/Resources/app` 及按修改时间降序排列的 `<root>/<hash_subdir>/resources/app`，经 `is_valid_vscode_app_dir` 读取 `product.json`（上限 `MAX_PRODUCT_JSON_BYTES = 4 MiB`）核验 `applicationName`（`code` / `code-insiders`）、`nameLong` / `nameShort` 以排除 Cursor 等分支编辑器。
     - 在 `<app_dir>` 下依次检查 `node_modules.asar.unpacked/@microsoft/copilot-sdk-<platform>/prebuilds/<platform>/<runtime_bin>` 与 `node_modules/@microsoft/copilot-sdk-<platform>/prebuilds/<platform>/<runtime_bin>`。
     - `extract_copilot_runtime_version` 提取顺序：Windows 优先经 `GetFileVersionInfoSizeW` / `GetFileVersionInfoW` / `VerQueryValueW` 读取 PE `VS_FIXEDFILEINFO`（`dwFileVersion` 为零时回退 `dwProductVersion`，格式 `{major}.{minor}.{build}`）；通用回退依次读取同级 `@microsoft/copilot-sdk-<platform>/package.json`、`<app_dir>/extensions/copilot/package.json`，最终兜底 `"built-in"`。
   - **路径归属判定**：`is_vscode_managed_path(path)` 将路径规范化为小写 `/` 后，命中 `/.vscode/extensions/`、`/.vscode-insiders/extensions/`，或同时包含 `/@microsoft/copilot-sdk-` 且文件名以 `copilot-runtime` 开头时返回 `true`。

2. **工具发现、版本探测与优先级仲裁**
   - `tool_discovery::is_vscode_copilot_shim` 与 `is_vscode_copilot_shim_launcher` 对 `tool == "copilot"` 同时拦截 `/copilot-shim/` 与 `/github.copilot-chat/copilotcli/`（含 symlink `canonicalize` 目标），在 `tool_executable_candidates`、`windows_preferred_path_default` 与 Unix `resolve_path_default_entry` 中排除占位器。
   - `infer_install_source` 与 `infer_install_source_for_install` 优先检查 `is_vscode_managed_path`（同时覆盖入口与 `real` 真身）返回 `"vscode"`。
   - `locate_tool_installations` 在完成既有独立安装搜索路径扫描后追加 `discover_vscode_cli_candidates(tool)`，按 `canonicalize` 真身去重并保持顺序为：**PATH 默认 → 其余独立安装 → VS Code 插件/内置运行时**。
   - `enumerate_tool_installations` 对 `headless_runtime == true` 的候选跳过 `run_probe_version_command`（不执行 `--version`），直接以预填 `metadata_version`（缺失兜底 `"built-in"`）标记 `runnable: true`、`source: "vscode"`。
   - `tool_version::probe_local_version` 在非 WSL 且既有 PATH 默认与目录扫描均返回 `ShellProbe::NotFound` 时调用 `probe_vscode_tool_version`（对 `HeadlessRuntime` 直接返回元数据版本，对 `Cli` 实测 `--version`）；若独立安装返回 `Found` 或 `FoundButFailed`，绝不覆盖。
   - `default_install(installs)` 按以下顺序选择默认安装：① `is_path_default == true`；② 非 `"vscode"` 独立安装恰有 1 处时选该独立安装（≥2 处独立安装仍返回 `None` 保持歧义）；③ 仅剩 `"vscode"` 安装时选首处。

3. **托管保护与生命周期隔离**
   - **升级保护（`tool_lifecycle_command.rs`）**：`resolve_update_command` 与 `installs_anchored_command` 均在最前方拦截 `default.source == "vscode"`（优先于 `prefers_official_update("claude")` 与 `npm` 兜底），返回 `UpdateCommand::Unmanaged`；若前端或直接执行进入 `build_tool_action_line`，由 `unmanaged_update_error` 返回受 VS Code 托管的明确报错。
   - **冲突免误报（`tool_lifecycle_command.rs`）**：`competing_installs` 排除 `source == "vscode" && !is_path_default` 的安装项；`is_conflicting` 与 `plan_command_for` 的 `needs_confirmation` 基于 `competing_installs` 计算，避免「1 处独立 CLI + VS Code 插件并存」或「Stable + Insiders 插件并存」误报冲突或弹出多余确认框。
   - **卸载保护（`tool_uninstall.rs`）**：`plan_and_removals` 入口按 `inst.source == "vscode"` 以及 `is_vscode_managed_path(Path::new(&inst.path))` / `is_vscode_managed_path(&inst.real)` 双重拒绝生成 `ToolUninstallPlan`；`candidates` 与 `uninstall` 均通过该入口，不阻断并存独立安装的正常卸载。
   - **Node 检查跳过（`tool_node_requirement.rs`）**：`update_node_version` 显式跳过 `inst.source == "vscode"`，防止落于 `node_modules*` 下的 `copilot-runtime` 触发误检。

4. **内部调用与供应商卡片「打开终端」**
   - **内部工具调用**：`tool_discovery::desktop_bundled_tool` 在无独立 CLI 时，对 `codex` 按 `codex_desktop_cli` → `discover_runnable_vscode_cli("codex")` 兜底，对 `claude` / `copilot` 直接回退 `discover_runnable_vscode_cli`（`tool_process` 下 `run_detected_tool_command_with_timeout`、`locate_detected_tool`、`detected_tool_command` 自动继承）；`codex_config::codex_cli_candidates` 在结尾追加 `push_vscode_codex_cli_candidates`（排在独立安装与 Codex Desktop 之后）。
   - **终端自动定位（`terminal_launch.rs`）**：`open_provider_terminal` 对 `AppType::Claude` / `AppType::Codex` / `AppType::Copilot` 在 `spawn_blocking` 中调用 `resolve_terminal_executable`：
     1. `has_path_default_tool(tool)` 为真 → `TerminalExecutableResolution::UsePathDefault`（维持裸命令与 shell alias 兼容性）；
     2. 否则调用 `locate_non_path_default_tool(tool)` 命中单个可运行二进制（含非 PATH 独立安装、Codex 桌面版或 VS Code 可运行 CLI）→ `TerminalExecutableResolution::Resolved(path)`；
     3. 否则若 `tool == "copilot"` 且 `has_vscode_headless_copilot_runtime()` 为真 → `TerminalExecutableResolution::CopilotHeadlessRuntimeOnly`，清理已创建的临时文件并返回中文错误 `COPILOT_HEADLESS_TERMINAL_ERROR`，不拉起空窗口；
     4. 其余返回 `NotFound`（保持既有行为）。
   - **安全启动改写（`ProviderLaunch::apply_resolved_executable`）**：
     - Unix：写入 `program_override`，`unix_launch_command_in` 使用 `user_shell_word(shell, ...)` 转义；
     - Windows：通过 `windows_shell_compatible_path` 剥离 `\\?\` 前缀，将路径写入批处理变量 `CC_SWITCH_CLI_BIN`（经 `build_windows_launch_env` 自动处理非 ASCII 用户名环境变量中转），`.cmd`/`.bat` 保留 `call "%CC_SWITCH_CLI_BIN%"`，`.exe` 剥去 `call` 改为 `"%CC_SWITCH_CLI_BIN%"`，保留全部 `--settings` / `-c` / `--model` / `skipPermissions` / `extraArgs` 参数。

5. **前端展示与交互**
   - `src/components/apps/AppsPage.tsx`：`SOURCE_LABEL` 新增 `vscode: "VS Code"`；当 `installs` 非空且全部 `install.source === "vscode"`（`isVscodeOnly`）时，在 `ToolRow` 行尾 `⋯` 菜单「卸载」上方渲染 `settings.toolInstallStandalone`（触发 `handleRunToolAction([tool], "install")`）。
   - `src/components/settings/ToolInstallRow.tsx`：将 `inst.source === "vscode"` 格式化显示为 `"VS Code"`。
   - `src/components/apps/useToolManagement.ts`：升级跳过提示分支在 `defaultInstall?.source === "vscode"` 时展示 `settings.toolUpgradeVscodeManagedDetail`。
   - `src/components/apps/ToolUninstallConfirmDialog.tsx`：对 `candidate.source === "vscode"` 的不可卸载候选展示 `settings.toolUninstallVscodeManagedDetail` 并保持单选框禁用。

## 5. 异常路径与关键约束

- **测试隔离守卫**：`vscode_install_roots()` 在 `crate::config::test_home_override().is_some()`（即使用 `TestHome` 设置 `CC_SWITCH_TEST_HOME`）时**严格禁止**访问宿主机注册表、`PATH`、`Program Files` 或 `/Applications`，仅读取 `CC_SWITCH_TEST_VSCODE_DIRS`（对应单测须标注 `#[serial]`）。
- **明确放到 PATH 的 VS Code 二进制**：若用户主动将 VS Code 扩展中的二进制加入系统 PATH 并成为 `is_path_default`，`competing_installs` 会将其计入竞争集合并正常触发冲突/确认提示，但升级与卸载依然受 `source == "vscode"` 保护。
- **Copilot 无头运行时误触发防护**：`discover_runnable_vscode_cli("copilot")` 仅筛选 `VsCodeCliKind::Cli`，因此 `tool_process` 与 `terminal_launch` 绝不会将 `copilot-runtime` 当成可交互或可传参 CLI 执行。
- **Windows PE 版本读取边界**：`read_windows_pe_file_version` 仅在 `#[cfg(target_os = "windows")]` 编译；非 PE 文件或非 Windows 平台自动回退 `package.json` 与 `"built-in"`。

## 6. 验证方法与待确认项

### 6.1 验证方法
- 后端单元测试：
  - `cargo test --manifest-path src-tauri/Cargo.toml vscode_cli`（`src-tauri/src/vscode_cli.rs` 内 8 项隔离与布局测试）
  - `cargo test --manifest-path src-tauri/Cargo.toml commands::misc::tool_discovery::tests::vscode`（来源分类、`copilot-shim` 过滤、优先级、冲突与升级保护）
  - `cargo test --manifest-path src-tauri/Cargo.toml probe_vscode_candidates_version`、`unmanaged_update_error_reports_vscode_managed_guidance`、`vscode_managed_installs_never_produce_uninstall_plan`、`codex_cli_candidates_appends_vscode_extension_after_standalone_and_desktop`
  - `cargo test --manifest-path src-tauri/Cargo.toml terminal_launch::tests::apply_resolved_executable` 与 `resolve_terminal_executable`
- 前端检查与单测：
  - `pnpm typecheck`
  - `pnpm test:unit tests/components/AppsPage.test.tsx tests/components/AppsPage.upgrades.test.tsx tests/components/AppsPage.uninstall.test.tsx tests/config/ciWorkflow.test.ts tests/config/localeParity.test.ts`

### 6.2 待确认项与残余风险
- 本文档由后台文档同步流程基于源码静态核对整理，未在本轮单独重跑构建与测试命令，状态保留 `draft`。
- 据任务归档 `TaskList/20261213-04-VSCode插件CLI识别改造/03_收尾汇报.md` 记录：macOS / Linux 真机运行时与桌面窗口内点击「打开终端」端到端交互尚未实测；4 个 Rust 文件的 `cargo fmt` 格式差异已于提交发布前统一格式化并通过检查。
- 残余维护风险：若上游扩展未来调整扩展目录内二进制相对路径，当前探测会安全降级为未找到而不报错，届时需补充 `extension_tool_spec` 的相对路径候选列表。

## 7. 上游同步后的能力边界（2026-12-19，draft）

- 展开多处安装列表可选非默认副本。`probe_tool_installations` 在每份报告的 `update_plans` 中返回可用计划，确认路径、版本、来源和命令后，将所选 `ToolUpdatePlan` 传入 `run_tool_lifecycle_action`。指定副本缺少计划时停止。普通升级和批量升级沿用原逻辑。
- 执行在生命周期队列锁内重新枚举，由 `matching_tool_update_plan` 重新生成并完整比对计划，不直接信任前端命令。npm 核验归属、精确 prefix 和对应 Node；Scoop 核对当前用户根、管理器、入口及实际目标，规范目标路径参与比对，拒绝残留、跨根和失效目标。
- 无法确认归属、未知/预发布版本、不支持布局或托管副本不开放指定升级；目标消失或计划变化直接拒绝，不回退默认安装。完成后按所选路径复查，版本不变或降低不报成功。队列锁不锁定文件系统和外部进程，执行瞬间仍有外部变化风险。
- tool_version.rs 的 prefetch_latest 对 npm 工具读取单一 registry dist-tags，Antigravity 读取自身发布清单；Claude 更新通道选择仍来自同一响应。已有请求超时及本地探测并行，但没有主源优先、延迟预取和多源回退完整链。
- VS Code 保护仍有效：resolve_update_command 对默认来源 vscode 返回 Unmanaged；tool_uninstall.rs 的 plan_for_install 按来源及路径拒绝卸载。不得因接入部分上游工具改进而放开托管目录写入或删除。
- 新增 WSL2 实机契约测试 wsl2_runs_tool_through_login_shell 带 ignore 属性，普通全测通过不能作为 WSL 实机已验收的依据。
- 原上游同步任务的缺口及测试隔离问题使当时 Standards / Spec 均未通过；指定副本缺口现已局部补齐，详见 [本地上游增量同步能力与验收边界](./upstream-incremental-sync.md)。本文保持 draft；未在本次文档维护中执行安装、升级、卸载或实机测试。

本节依据当前源码差异与 `TaskList/20261219-02-CLI副本与模型预设改造/03_收尾汇报.md` 增量维护；本次未重跑测试或构建，归档测试结果不代表真实升级或模型 API 实测，状态保持 `draft`。
真实 Scoop junction 切换、管理器移除、跨平台和 WSL 实机仍未验证。
