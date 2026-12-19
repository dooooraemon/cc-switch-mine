/// 从 scoop `.shim` 的内容解析它所属的 scoop app 名。纯字符串、不碰 fs，全平台可单测。
///
/// scoop 只给 exe 目标写 `<shims>/<name>.shim`（`lib/core.ps1` 的 `shim` 函数），内容
/// 是一行 `path = "<真身>"`（可能带 UTF-8 BOM / CRLF：旧版本 scoop 用 `Set-Content` 写会
/// 带 BOM），真身形如 `<scoop_root>/apps/<app>/current/<exe>`。`current` 是指向版本目录
/// 的 junction，所以 app 名只能取 `apps` 的下一段，**不能拿命令名猜**——实测
/// claude→claude-code、omp→oh-my-pi、pi→pi-coding-agent、opencode→opencode2（#9789）。
///
/// 只认 `<app>` 后紧跟 `current` 的窗口，并从后往前找：scoop 根目录自己也可能叫 `apps`
/// （`D:\apps\Scoop\apps\<app>\current\...`）。认不出（npm 全局包的 `<name>.cmd` 没有
/// `.shim`、`scoop shim add` 的自建 shim、`NO_JUNCTION` 下指向版本目录）就返回 None，
/// 调用方保持既有判定，不猜、不回 npm。
#[cfg(any(target_os = "windows", test))]
pub(super) fn scoop_app_from_shim_text(text: &str) -> Option<String> {
    let target = scoop_target_from_shim_text(text)?;
    scoop_app_from_target(&target)
}

#[cfg(any(target_os = "windows", test))]
fn scoop_target_from_shim_text(text: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines().find_map(|line| {
        Some(
            line.trim()
                .strip_prefix("path")?
                .trim_start()
                .strip_prefix('=')?
                .trim()
                .trim_matches('"')
                .to_owned(),
        )
    })
}

#[cfg(any(target_os = "windows", test))]
fn scoop_app_from_target(target: &str) -> Option<String> {
    let segments: Vec<&str> = target
        .split(['\\', '/'])
        .filter(|segment| !segment.is_empty())
        .collect();
    segments
        .windows(3)
        .rev()
        .find(|window| {
            window[0].eq_ignore_ascii_case("apps") && window[2].eq_ignore_ascii_case("current")
        })
        .map(|window| window[1].to_owned())
        .filter(|app| !app.is_empty())
}

use super::*;

pub(super) fn normalize_requested_tools(tools: &[String]) -> Vec<&'static str> {
    let set: std::collections::HashSet<&str> = tools.iter().map(|s| s.as_str()).collect();
    TOOLS
        .iter()
        .map(|tool| tool.id)
        .filter(|tool| set.contains(tool))
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub(super) enum ToolLifecycleAction {
    Install,
    Update,
}

impl FromStr for ToolLifecycleAction {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "install" => Ok(Self::Install),
            "update" => Ok(Self::Update),
            _ => Err(format!("Unsupported tool action: {value}")),
        }
    }
}

pub(super) fn build_tool_lifecycle_command(
    tools: &[&str],
    action: ToolLifecycleAction,
    wsl_shell_by_tool: Option<&HashMap<String, WslShellPreferenceInput>>,
) -> Result<String, String> {
    let mut lines = Vec::new();

    #[cfg(not(target_os = "windows"))]
    {
        // set -e 让任一步失败即中止;set -o pipefail 保留为管道命令的兜底防线。
        // 当前官方 installer 路径已避免 `curl | bash`,但未来若新增管道命令,
        // 仍应让管道前段失败参与整条脚本判定。
        lines.push("set -e".to_string());
        lines.push("set -o pipefail".to_string());
    }

    // .bat 以 UTF-8 写入，cmd 却按控制台代码页（中文系统 936、西文 437/850）解析，
    // 用户名含非 ASCII 字符时锚定的 npm.cmd 路径会乱码（#8034）。首行是纯 ASCII，
    // 任何代码页都能正确解析；chcp 之后的行按 UTF-8 读。CREATE_NO_WINDOW 下这是
    // 独立的隐藏控制台，不影响用户终端。
    #[cfg(target_os = "windows")]
    {
        lines.push("@chcp 65001>nul".to_string());
        lines.push("@echo off".to_string());
    }

    for tool in tools {
        let label = tool_spec(tool).display_name;
        lines.push(format!("echo ========== {label} =========="));

        let pref = wsl_shell_by_tool.and_then(|m| m.get(*tool));
        let line = build_tool_action_line(
            tool,
            action,
            pref.and_then(|p| p.wsl_shell.as_deref()),
            pref.and_then(|p| p.wsl_shell_flag.as_deref()),
        )?;
        lines.push(line);

        #[cfg(target_os = "windows")]
        lines.push("if errorlevel 1 exit /b %errorlevel%".to_string());

        #[cfg(not(target_os = "windows"))]
        lines.push(String::new());
    }

    Ok(lines.join(if cfg!(target_os = "windows") {
        "\r\n"
    } else {
        "\n"
    }))
}

/// 官方 shell installer 都不用 `curl | bash` 这种 pipe 形式（仍然用 curl 下载，
/// 只是先落到临时文件再交给 bash 执行）:WSL 分支会在
/// `wsl.exe ... -- sh -c "<cmd>"` 子 shell 里执行命令,外层脚本的 `set -o pipefail`
/// 不会继承进去;而 WSL 默认 shell 可能是 dash/ash,也不能假设支持 `set -o pipefail`。
/// 先下载到 mktemp 文件再交给 bash,能让 curl 失败稳定变成整条命令失败。
const CLAUDE_INSTALL_UNIX: &str =
    "bash -c 'tmp=$(mktemp) && curl -fsSL https://claude.ai/install.sh -o $tmp && bash $tmp; status=$?; rm -f $tmp; exit $status'";
/// Codex 官方独立安装器（POSIX sh 脚本）。独立安装版的 `codex update` 内部跑的正是
/// `curl ... | sh` 且没开 pipefail——实测断网时 curl 失败、sh 读到空脚本 exit 0，
/// `codex update` 仍打印 "Update ran successfully" 并 exit 0。所以不走 `codex update`，
/// 由这里下载到临时文件再执行，curl 失败会如实变成整条命令失败。
/// 只用于锚定升级（Windows 用 `CODEX_INSTALL_WINDOWS_SCRIPT`；WSL 不锚定），故按平台 gate。
#[cfg(not(target_os = "windows"))]
pub(super) const CODEX_INSTALL_UNIX: &str =
    "bash -c 'tmp=$(mktemp) && curl -fsSL https://chatgpt.com/codex/install.sh -o $tmp && sh $tmp; status=$?; rm -f $tmp; exit $status'";

/// Antigravity CLI 官方 installer：把原生二进制放进 `~/.local/bin`，再跑 `agy install`
/// 把该目录加进 shell 配置。目标处已有 `agy` 时它只提示已安装、exit 0，所以只用于新装；
/// 升级一律走 `agy update`（实测非 TTY 下照常检查并安装）。
const AGY_INSTALL_UNIX: &str =
    "bash -c 'tmp=$(mktemp) && curl -fsSL https://antigravity.google/cli/install.sh -o $tmp && bash $tmp; status=$?; rm -f $tmp; exit $status'";

#[cfg(target_os = "windows")]
const AGY_INSTALL_WINDOWS_SCRIPT: &str = "irm https://antigravity.google/cli/install.ps1 | iex";
#[cfg(target_os = "windows")]
const CODEX_INSTALL_WINDOWS_SCRIPT: &str = "irm https://chatgpt.com/codex/install.ps1 | iex";

#[cfg(target_os = "windows")]
fn powershell_encoded_command(script: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    STANDARD.encode(bytes)
}

#[cfg(target_os = "windows")]
fn agy_install_windows_command() -> String {
    format!(
        "powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand {}",
        powershell_encoded_command(AGY_INSTALL_WINDOWS_SCRIPT)
    )
}

/// Codex 官方独立安装器（`install.sh` / `install.ps1`）装出的一处安装。
///
/// 布局（2026-09 实测 install.sh、读 install.ps1）：发布包在
/// `<CODEX_HOME>/packages/standalone/releases/<ver>-<target>/`，`current` 指向当前版本；
/// PATH 上的入口放在 `CODEX_INSTALL_DIR`（POSIX 默认 `~/.local/bin` 下的软链，Windows 默认
/// `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin` 这个 junction），真身都解析到发布包里。
/// 它既不归 npm 管，也不在 `prefers_official_update` 里，此前锚定落空、退回裸
/// `npm i -g` 另装一份 npm 版（#7650）。
#[derive(Debug, PartialEq, Eq)]
struct CodexStandaloneInstall {
    /// 入口所在目录，重跑 installer 时作为 `CODEX_INSTALL_DIR` 写回同一处。
    install_dir: String,
    /// 从真身路径截出的 `CODEX_HOME`；GUI 进程拿不到用户 shell 里设的 `CODEX_HOME`，
    /// 不显式传会装进默认的 `~/.codex`，入口指向的那份原地不动。
    codex_home: Option<String>,
}

/// 纯字符串判定、不碰 fs，POSIX / Windows 路径都能在任一平台单测。
fn codex_standalone_install(bin_path: &str, real_target: &str) -> Option<CodexStandaloneInstall> {
    let install_dir = parent_dir(bin_path);
    if install_dir.is_empty() {
        return None;
    }
    let normalized_real = real_target.replace('\\', "/").to_ascii_lowercase();
    if let Some(idx) = normalized_real.find("/packages/standalone/") {
        // `replace` 与 `to_ascii_lowercase` 都不改字节长度，下标可直接用于原串。
        // Windows 的 real 是 canonicalize 出的 `\\?\` verbatim 路径，交给 installer 前还原。
        let home = &real_target[..idx];
        let home = match home.strip_prefix(r"\\?\UNC\") {
            Some(unc) => format!(r"\\{unc}"),
            None => home.strip_prefix(r"\\?\").unwrap_or(home).to_string(),
        };
        if !home.is_empty() {
            return Some(CodexStandaloneInstall {
                install_dir,
                codex_home: Some(home),
            });
        }
    }
    // canonicalize 失败时 real 就是入口本身；Windows 默认入口目录仍能认出来，
    // 只是拿不到 CODEX_HOME，交给 installer 用默认值。
    let normalized_bin = bin_path.replace('\\', "/").to_ascii_lowercase();
    normalized_bin
        .contains("/programs/openai/codex/bin/")
        .then_some(CodexStandaloneInstall {
            install_dir,
            codex_home: None,
        })
}

/// 重跑官方 installer 升级独立安装那一处。显式传 `CODEX_INSTALL_DIR` / `CODEX_HOME`
/// 写回探测到的位置（实测自定义目录时会原地升级、不在默认目录多装一份）；
/// `CODEX_NON_INTERACTIVE=1` 与 `codex update` 自己重跑 installer 时的做法一致。
#[cfg(not(target_os = "windows"))]
fn codex_installer_update_command(install: &CodexStandaloneInstall) -> String {
    let mut env = format!(
        "CODEX_NON_INTERACTIVE=1 CODEX_INSTALL_DIR={}",
        shell_single_quote(&install.install_dir)
    );
    if let Some(home) = &install.codex_home {
        env.push_str(&format!(" CODEX_HOME={}", shell_single_quote(home)));
    }
    format!("{env} {CODEX_INSTALL_UNIX}")
}

#[cfg(target_os = "windows")]
fn codex_installer_update_command(install: &CodexStandaloneInstall) -> String {
    // PowerShell 单引号字面量里 `'` 写作 `''`；整段经 EncodedCommand 传入，不经 cmd 解析。
    let quote = |value: &str| value.replace('\'', "''");
    let mut script = format!(
        "$env:CODEX_NON_INTERACTIVE = '1'; $env:CODEX_INSTALL_DIR = '{}'; ",
        quote(&install.install_dir)
    );
    if let Some(home) = &install.codex_home {
        script.push_str(&format!("$env:CODEX_HOME = '{}'; ", quote(home)));
    }
    script.push_str(CODEX_INSTALL_WINDOWS_SCRIPT);
    format!(
        "powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand {}",
        powershell_encoded_command(&script)
    )
}

#[derive(Debug, Clone, Copy)]
enum LifecycleCommandShell {
    Posix,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    WindowsBatch,
}

fn bare_official_update_command(tool: &str) -> Option<String> {
    tool_spec(tool)
        .official_update_args
        .map(|args| format!("{} {args}", super::tool_executable(tool)))
}

fn chain_update_commands(
    primary: String,
    fallback: String,
    shell: LifecycleCommandShell,
) -> String {
    if fallback.trim().is_empty() {
        return primary;
    }
    match shell {
        LifecycleCommandShell::Posix => format!("{primary} || {fallback}"),
        // 这段最终会被外层再包成 `call <command>`。fallback 若是 npm.cmd/pnpm.cmd,
        // `||` 右侧也必须显式 `call`,否则批处理会转移控制权并跳过后续工具。
        LifecycleCommandShell::WindowsBatch => format!("{primary} || call {fallback}"),
    }
}

fn tool_action_shell_command_for_shell(
    tool: &str,
    action: ToolLifecycleAction,
    shell: LifecycleCommandShell,
) -> Option<String> {
    // 没有 npm 包。重跑 installer 不会升级（已安装就直接退出），升级失败也不拿它兜底。
    if tool == "agy" {
        return Some(match (action, shell) {
            (ToolLifecycleAction::Install, LifecycleCommandShell::Posix) => {
                AGY_INSTALL_UNIX.to_string()
            }
            #[cfg(target_os = "windows")]
            (ToolLifecycleAction::Install, LifecycleCommandShell::WindowsBatch) => {
                agy_install_windows_command()
            }
            #[cfg(not(target_os = "windows"))]
            (ToolLifecycleAction::Install, LifecycleCommandShell::WindowsBatch) => return None,
            (ToolLifecycleAction::Update, _) => "agy update".to_string(),
        });
    }

    let install = tool_spec(tool).npm_install_command()?;
    match action {
        ToolLifecycleAction::Install => Some(install),
        ToolLifecycleAction::Update => match prefers_official_update(tool, shell)
            .then(|| bare_official_update_command(tool))
            .flatten()
        {
            Some(update) => Some(chain_update_commands(update, install, shell)),
            None => Some(install),
        },
    }
}

fn tool_action_shell_command(tool: &str, action: ToolLifecycleAction) -> Option<String> {
    #[cfg(target_os = "windows")]
    let shell = LifecycleCommandShell::WindowsBatch;
    #[cfg(not(target_os = "windows"))]
    let shell = LifecycleCommandShell::Posix;

    tool_action_shell_command_for_shell(tool, action, shell)
}

/// Windows host 上的 WSL 分支专用:`tool_action_shell_command` 在 Windows target 编译
/// 出的版本会包含 Windows batch 语义(例如 `|| call npm ...`)且 hermes 会返回
/// Windows PowerShell installer,但跨 `wsl.exe` 边界后跑的是 Linux。这个 wrapper
/// 强制生成 POSIX 版命令。
#[cfg(target_os = "windows")]
fn wsl_tool_action_shell_command(tool: &str, action: ToolLifecycleAction) -> Option<String> {
    match action {
        ToolLifecycleAction::Install => {
            let command = posix_install_command_for(tool);
            if command.is_empty() {
                None
            } else {
                Some(command)
            }
        }
        ToolLifecycleAction::Update => {
            tool_action_shell_command_for_shell(tool, action, LifecycleCommandShell::Posix)
        }
    }
}

fn build_tool_action_line(
    tool: &str,
    action: ToolLifecycleAction,
    wsl_shell: Option<&str>,
    wsl_shell_flag: Option<&str>,
) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        // ① WSL 工具(override 是 UNC `\\wsl$\<distro>\...`):锚定的绝对路径是 Windows
        //    主机路径,跨 wsl.exe 进入 distro 文件系统后无效;且 enumerate 不参与 WSL。
        //    install 走 POSIX 安装优先级,update 走 POSIX 静态/官方 update 命令,
        //    再通过 wsl.exe -d distro --exec sh 包一层（--exec 跳过 WSL 默认 shell）。
        //    **必须用 wsl_tool_action_shell_command 而非 tool_action_shell_command**:
        //    后者在 Windows target 给 hermes 返回 PowerShell installer,且 Windows batch
        //    语义也不适合跨 wsl.exe;这里统一替换为 POSIX 版安装/更新命令。
        if let Some(distro) = wsl_distro_for_tool(tool) {
            let command = wsl_tool_action_shell_command(tool, action)
                .ok_or_else(|| format!("Unsupported tool action target: {tool}"))?;
            return build_wsl_tool_action_line(&distro, &command, wsl_shell, wsl_shell_flag);
        }
        // ② Windows 原生 update 锚定;install 走静态(install.sh 是 bash 脚本,Windows
        //    无意义)。**`enumerate_tool_installations` 在这里 per-tool 重做、与前端
        //    probe 阶段算过的结果不共享是 by design**:run_tool_lifecycle_action 是
        //    独立 IPC 调用,不信任前端回传的命令字符串(避免命令注入面扩大);前端是
        //    逐工具触发 lifecycle,batch 化会破坏"逐工具独立成败"的 UX。
        let command = match action {
            ToolLifecycleAction::Update => {
                let installs = enumerate_tool_installations(tool);
                match resolve_update_command(tool, &installs) {
                    UpdateCommand::Anchored(command) | UpdateCommand::Static(command) => command,
                    UpdateCommand::Unmanaged => {
                        return Err(unmanaged_update_error(tool, &installs));
                    }
                }
            }
            ToolLifecycleAction::Install => {
                static_fallback_command_for(tool, ToolLifecycleAction::Install)
            }
        };
        if command.is_empty() {
            return Err(format!("Unsupported tool action target: {tool}"));
        }
        // .bat 调用 .cmd/.bat 必须用 `call` 否则当前脚本被替换、后续 `if errorlevel`
        // 行被跳过;对 .exe 加 call 无害(等同直接调用)。锚定命令头部可能是 .cmd
        // (npm/pnpm)或 .exe(volta),静态命令头部是 `npm`(也是 .cmd)、`py` 等——
        // 全部加 `call ` 前缀,风格统一且语义正确。含空格的头部已被 `win_quote_path_for_batch`
        // 加上双引号,call 对带引号的路径解析正常。
        Ok(format!("call {command}"))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (wsl_shell, wsl_shell_flag);
        // update 锚定到命令行实际命中的那处（写回同一个 node / brew / 原生安装器），
        // 而非裸 `npm` 落到 PATH 第一个 npm；install 走「上游推荐 || npm 兜底」短路链
        // （有 native installer 的工具如 claude/opencode/hermes），其余仍裸 npm。
        let command = match action {
            ToolLifecycleAction::Update => {
                let installs = enumerate_tool_installations(tool);
                match resolve_update_command(tool, &installs) {
                    UpdateCommand::Anchored(command) | UpdateCommand::Static(command) => command,
                    UpdateCommand::Unmanaged => {
                        return Err(unmanaged_update_error(tool, &installs));
                    }
                }
            }
            ToolLifecycleAction::Install => install_command_for(tool),
        };
        if command.is_empty() {
            return Err(format!("Unsupported tool action target: {tool}"));
        }
        Ok(command)
    }
}

/// WSL 安装 / 升级在「自动」shell 下的载荷：bash / zsh 用 `$SHELL -lic` 读 rc 文件，
/// 其余（fish 不认 POSIX 语法、dash 等不一定支持 `-i`）仍用原来的 `sh -c`。
/// 只跑一次、不做 `-lic || -lc || -c` 兜底：安装命令失败时重试会把升级跑两遍。
/// 用户显式选了启动标志（调用方已校验）时两边都用它，与版本探测保持一致。
/// 模板里不写双引号；`shell_single_quote` 转义单引号时生成的 `'"'"'` 总是成对的，
/// 外层转成 `\"` 后不改变 cmd.exe 引号的奇偶，`wsl.exe --exec` 拆参数时再还原成 `"`。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn wsl_login_shell_payload(command: &str, flag: Option<&str>) -> String {
    let (login_flag, sh_flag) = flag.map_or(("-lic", "-c"), |flag| (flag, flag));
    format!(
        "case ${{SHELL##*/}} in bash|zsh) s=$SHELL f={login_flag};; *) s=sh f={sh_flag};; esac; exec $s $f {}",
        shell_single_quote(command)
    )
}

#[cfg(target_os = "windows")]
fn build_wsl_tool_action_line(
    distro: &str,
    command: &str,
    force_shell: Option<&str>,
    force_shell_flag: Option<&str>,
) -> Result<String, String> {
    if !is_valid_wsl_distro_name(distro) {
        return Err(format!("Invalid WSL distro name: {distro}"));
    }

    // 未指定 shell 时，交给用户的登录 shell 跑（#8110）：裸 `sh -c` 不读 rc 文件，
    // nvm / mise / fnm 放进 PATH 的 npm 找不到。
    // 必须用 `--exec`：`-- <命令行>` 会先经 WSL 默认 shell 的 `$SHELL -c` 解析一遍，
    // 载荷里只在内层定义的 `$s` / `$f` 会被提前展开成空串（同 tool_uninstall::wsl_process）。
    let Some(force_shell) = force_shell else {
        if let Some(flag) = force_shell_flag.filter(|flag| !is_valid_shell_flag(flag)) {
            return Err(format!("Invalid WSL shell flag: {flag}"));
        }
        return Ok(format!(
            "wsl.exe -d {distro} --exec sh -c {}",
            windows_cmd_double_quote_arg(&wsl_login_shell_payload(command, force_shell_flag))
        ));
    };
    let shell = force_shell.rsplit('/').next().unwrap_or(force_shell);
    if !is_valid_shell(shell) {
        return Err(format!("Invalid WSL shell: {shell}"));
    }

    let flag = if let Some(flag) = force_shell_flag {
        if !is_valid_shell_flag(flag) {
            return Err(format!("Invalid WSL shell flag: {flag}"));
        }
        flag
    } else {
        default_flag_for_shell(shell)
    };

    // 同上用 `--exec`：否则 WSL 默认 shell 先把命令里的 `$(mktemp)` / `$tmp` / `$?` 展开掉，
    // 官方安装脚本根本跑不起来。
    Ok(format!(
        "wsl.exe -d {distro} --exec {shell} {flag} {}",
        windows_cmd_double_quote_arg(command)
    ))
}
/// 取路径的父目录(纯字符串截断,不碰 fs):`/a/b/npm` → `/a/b`、`C:\a\b\npm.cmd`
/// → `C:\a\b`、混合分隔符 `C:\a/b\npm` → `C:\a/b`。无父目录返回空串。
///
/// 平台无关:`\` 和 `/` 都识别,取两者最右出现位置。`Option<usize>` 的 Ord 让
/// `None < Some(_)`,所以 `rfind('\\').max(rfind('/'))` 自动取存在的那个、两者都
/// 存在时取靠右的——比 `or_else` 优先取一种正确(混合分隔符不会拿错父目录)。
/// 跨平台 fs separator 在两侧均接受,使 macOS/Linux 上的 cargo test 也能跑 Windows
/// 路径用例(`parent_dir_cases::mixed_separators_takes_rightmost`)。空串语义由上游
/// `sibling_bin` 的 `is_empty()` 检查转成 None → 锚定整体退化到静态兜底。
pub(super) fn parent_dir(p: &str) -> String {
    match p.rfind('\\').max(p.rfind('/')) {
        Some(i) if i > 0 => p[..i].to_string(),
        _ => String::new(),
    }
}

/// 从 canonicalize 后的真身路径提取 Homebrew formula 名：
/// `/opt/homebrew/Cellar/gemini-cli/0.13.0/...` → `Some("gemini-cli")`。
/// 非 Cellar 路径（= 不是 formula，可能是 Homebrew 的 node 装的 npm 全局包）返回 None。
/// 关键区分：formula 即便内部用 node，真身也落在 `Cellar/<formula>/` 下；而 Homebrew
/// npm 全局包落在 `/opt/homebrew/lib/node_modules`（不含 Cellar）。两者升级命令不同。
#[cfg(not(target_os = "windows"))]
pub(super) fn brew_formula_from_path(real: &str) -> Option<String> {
    brew_token_from_path(real, "Cellar")
}

/// 从 canonicalize 后的真身路径提取 Homebrew cask token：
/// `/opt/homebrew/Caskroom/codex/0.146.0/bin/codex` → `Some("codex")`。
/// 非 Caskroom 路径返回 None。Cask 是预编译二进制，不走 node；若误判成 Homebrew
/// npm 全局包，会用 sibling `npm i -g` 覆盖 `/opt/homebrew/bin/<tool>` 并触发 EEXIST。
#[cfg(not(target_os = "windows"))]
pub(super) fn brew_cask_from_path(real: &str) -> Option<String> {
    brew_token_from_path(real, "Caskroom")
}

/// Homebrew 安装目录形如 `<prefix>/{Cellar,Caskroom}/<token>/<version>/...`。
/// 取出 `marker` 后的第一段作为 formula 名或 cask token；大小写不敏感，兼容
/// `/usr/local/Caskroom`（Intel）与 `/opt/homebrew/Caskroom`（Apple Silicon）。
#[cfg(not(target_os = "windows"))]
fn brew_token_from_path(real: &str, marker: &str) -> Option<String> {
    let mut segs = real.split('/');
    while let Some(seg) = segs.next() {
        if seg.eq_ignore_ascii_case(marker) {
            return segs.next().filter(|s| !s.is_empty()).map(|s| s.to_string());
        }
    }
    None
}

/// Cellar formula 或 Caskroom cask 都由 Homebrew 拥有，升级必须走 brew，
/// 任一命中即视为 brew-managed。
#[cfg(not(target_os = "windows"))]
pub(super) fn is_brew_managed_path(real: &str) -> bool {
    brew_formula_from_path(real).is_some() || brew_cask_from_path(real).is_some()
}

/// 含空格才用 POSIX 单引号包一层,否则保持裸路径——命令展示更干净。
/// claude / brew / volta / bun / npm 五个锚定分支共用,避免"含空格"判定漂移。
///
/// **仅按空格判定,不防其他 shell 元字符**(`$` / `` ` `` / `'` / `"` / `;` 等)。
/// 调用方传入的是探测得到的可执行路径(`enumerate_tool_installations` 里来源于
/// `Path::display()`),实际 macOS/Linux 上 home dir 名几乎不允许这类字符、
/// npm/brew/volta/bun 也不会装到含这类字符的路径,与 diff 前内联在 npm 分支里的
/// `if npm.contains(' ')` 实现等价。若未来要扩广,改成 `shell_single_quote` 无条件
/// 包裹即可,但会失去"无空格时的清洁展示"。
#[cfg(not(target_os = "windows"))]
fn quote_path_if_spaced(p: &str) -> String {
    if p.contains(' ') {
        shell_single_quote(p)
    } else {
        p.to_string()
    }
}

/// 锚定路径走 `.bat` 文件且**被 `call` 调用**,需要为 batch 特殊字符做两层防御:
///
/// **(1) `%` 经历两轮 percent expansion → 用 4 个 `%` 转义**。.bat 中字面 `%` 的
/// 标准转义是 `%%`,但 `call` 命令(Microsoft `call /?`:"percent (%) expansion is
/// performed on each parameter")**在 batch parser 处理完 `%%` → `%` 后自己再做一轮**。
/// 所以源 .bat 里写 `%%FOO%%`,batch 一轮变 `%FOO%`,call 二轮当成 variable reference
/// 又展开一次——要让最终 call 看到字面 `%FOO%` 必须写 `%%%%FOO%%%%`(一轮 → `%%FOO%%`,
/// 二轮 → `%FOO%` 字面)。这是 cmd 唯一**引号无法保护**的字符:引号内的 `%` 仍参与
/// 两轮 expansion。
///
/// **(2) token 边界 / escape 字符触发外层双引号**:`' '` `'&'` `'('` `')'` `'^'`
/// `';'` `'<'` `'>'` `'|'` `','` 任一出现即包引号。NTFS 允许这些字符出现在路径中,
/// 不包会让 cmd 把路径切成多 token、`^` 又会触发 escape;引号内它们是字面意义,
/// 而且 call 二次解析对引号内的它们也不会做特殊处理(`^` 在引号内失去 escape 作用,
/// token 边界字符在引号内是字面)。
///
/// `!`(delayed expansion)只在 `setlocal enabledelayedexpansion` 下生效——我们
/// .bat 头只有 `chcp 65001` 和 `@echo off`、没开,所以不需要处理。`'` 在 cmd 中无特殊意义。
///
/// 镜像 POSIX `quote_path_if_spaced` 的"轻量条件包装"语义:不含任何特殊字符就保持
/// 裸路径(命令展示更干净),否则用 `win_double_quote` 包并做必要转义。
#[cfg(target_os = "windows")]
pub(super) fn win_quote_path_for_batch(p: &str) -> String {
    // `%` 经历两轮 expansion:.bat parser 一轮 + `call` 二轮(Microsoft `call /?`:
    // "percent (%) expansion is performed on each parameter")。要让 call 最终看到
    // 字面 `%` 需要 4 个 → `%%%%`(batch 一轮 → `%%`,call 二轮 → `%` 字面)。
    // 引号内仍参与两轮 expansion,所以这一步独立于外层引号、必须无条件做。
    let escaped = if p.contains('%') {
        p.replace('%', "%%%%")
    } else {
        p.to_string()
    };
    // 注:`needs_quote` 基于**原路径** `p` 判断,不能用 `escaped`——后者引入的 `%`
    // 字符不算"特殊触发字符",否则含 `%` 的路径会被错误地额外加引号。
    let needs_quote = p
        .chars()
        .any(|c| matches!(c, ' ' | '&' | '(' | ')' | '^' | ';' | '<' | '>' | '|' | ','));
    if needs_quote {
        win_double_quote(&escaped)
    } else {
        escaped
    }
}

/// Windows 版 sibling 推导:在 `<bin_path 父目录>` 下按 `ext_candidates` 顺序找
/// 第一个存在的 `<exe_basename>.<ext>` 文件,返回该绝对路径。
///
/// **与 POSIX `sibling_bin` 的关键区别:这里碰 fs**——Windows 上 npm/pnpm 的入口
/// 实际扩展名可能是 `.cmd` 也可能是 `.exe`(Node.js installer 装的是 `npm.cmd`、
/// 部分 pnpm 是 `pnpm.exe`),纯字符串拼接无法知道哪个真的存在,猜错会拼出
/// "GUI 执行时 file not found" 的命令。fs 检查放进 helper、单测用 tempdir 覆盖,
/// 让上层 `anchored_command_from_paths` 仍保持"接收已锚定路径"的接口形态。
///
/// **TOCTOU 是 by design**:预检 `is_file` 是为了让确认对话框展示真实命令字符串;
/// 检查到执行之间被外部进程(卸载器 / nvm switch / 杀软隔离)移走文件 → cmd /C
/// 报 ENOENT,toast 显示错误。不要在执行前再做二次预检——双重 syscall 也解决不了 race。
///
/// 候选扩展名顺序按工具 idiom:npm/pnpm 优先 `.cmd`(node 装的),volta 优先 `.exe`
/// (Volta 是 Rust 写的 native binary)。
///
/// **不用 `which::which_in` 的理由**:per-tool 扩展名优先级(volta 偏 `.exe`、npm/pnpm
/// 偏 `.cmd`)与 PATHEXT 的固定顺序不一致,而且只为这一处加 `which` 依赖收益不抵 audit
/// surface。`PathBuf::join` 让 separator 选择交给 std,避免 `format!("{dir}\\...")`
/// 硬编码 `\\` 在混合分隔符 bin_path 下产出丑陋路径。
///
/// 空 dir 或所有候选都不存在 → None,上游退化到静态命令,与 POSIX 路径同款语义。
#[cfg(target_os = "windows")]
pub(super) fn sibling_bin_with_ext(
    bin_path: &str,
    exe_basename: &str,
    ext_candidates: &[&str],
) -> Option<String> {
    let dir = parent_dir(bin_path);
    if dir.is_empty() {
        return None;
    }
    let dir = std::path::PathBuf::from(dir);
    for ext in ext_candidates {
        let candidate = dir.join(format!("{exe_basename}.{ext}"));
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

/// `bin_path` 是不是一个 scoop shim：scoop 只给 exe 目标写 `<shims>/<name>.shim`，
/// 读它解析出 app 名。`.shim` 缺失（npm 全局包的 `.cmd`、scoop 自带 node 里的
/// `apps/nodejs24/current/bin/*`）或解析不出 `apps/<app>/current` 就返回 None，让上层
/// 保持既有的 npm / unmanaged 判定（#7650 不倒退）。
#[cfg(target_os = "windows")]
pub(super) fn scoop_shim_app(bin_path: &str) -> Option<String> {
    let stem = std::path::Path::new(bin_path)
        .file_stem()?
        .to_string_lossy()
        .to_ascii_lowercase();
    let shim = sibling_bin_with_ext(bin_path, &stem, &["shim"])?;
    scoop_app_from_shim_text(&std::fs::read_to_string(shim).ok()?)
}

/// scoop 渠道的升级命令：`<shims>/scoop.cmd update <app>`。用绝对路径而非裸 `scoop`——
/// GUI 进程的 PATH 由 SCM / explorer 给，不保证含 scoop shims。`scoop.cmd` 不在（自定义
/// root 没装 scoop 本体等）时返回 None，由上层给出 unmanaged 提示，绝不回 npm。
#[cfg(target_os = "windows")]
pub(super) fn scoop_update_command(bin_path: &str, app: &str) -> Option<String> {
    let scoop = sibling_bin_with_ext(bin_path, "scoop", &["cmd", "exe"])?;
    Some(format!("{} update {app}", win_quote_path_for_batch(&scoop)))
}

/// 返回 `<bin_path 同目录>/<exe>` 的绝对路径。bin_path 是命令行命中的入口
/// (如 `/opt/homebrew/bin/gemini`、`~/.volta/bin/codex`),`exe` 是与之共处一个
/// bin 目录的另一个可执行(`brew` / `volta` / `bun` / `npm`)——这些包管理器
/// 都把自己的 cli 跟它们安装的命令并列放在同一个 bin 目录,所以"同目录推导"
/// 是可靠的绝对路径来源。
///
/// **dir 为空(bin_path 不含 `/`) → 返回 None**:此时无法推导出绝对路径,让上游
/// `anchored_command_from_paths` 整体退化为 None,调用方落到静态命令兜底——而非
/// 悄悄拼出 `npm i -g <pkg>` 这种依赖 PATH 的指令,违背"必须绝对路径"不变量。
/// 实际从 `enumerate_tool_installations` 走的 bin_path 都是 `Path::display()` 出
/// 来的绝对路径,这条防线不期望被触发,但闭合了 helper 与函数文档的语义一致。
#[cfg(not(target_os = "windows"))]
pub(super) fn sibling_bin(bin_path: &str, exe: &str) -> Option<String> {
    let dir = parent_dir(bin_path);
    if dir.is_empty() {
        None
    } else {
        Some(format!("{dir}/{exe}"))
    }
}

/// Build an npm command anchored to the same Node installation as `bin_path`.
///
/// npm's POSIX launcher is normally a JavaScript file with an
/// `#!/usr/bin/env node` shebang. Calling npm by absolute path therefore does
/// not make it independent of PATH: `env` still needs to find `node`. GUI apps
/// commonly inherit only the system PATH, while nvm/fnm/mise keep Node in a
/// user directory. Prefixing npm's sibling directory makes both npm and its
/// transitive Node interpreter resolve to the installation we selected.
#[cfg(not(target_os = "windows"))]
fn anchored_npm_command(bin_path: &str, args: &str) -> Option<String> {
    let dir = parent_dir(bin_path);
    if dir.is_empty() {
        return None;
    }
    let npm = sibling_bin(bin_path, "npm")?;
    Some(format!(
        "PATH={}:\"$PATH\" {} {args}",
        shell_single_quote(&dir),
        quote_path_if_spaced(&npm)
    ))
}

/// POSIX 官方自升级内部再调 npm 时，用环境变量放行该包的 postinstall 与 optional
/// dependency（含义同 `npm_install_extra_args`），只作用于紧随其后的那条命令。
#[cfg(not(target_os = "windows"))]
fn npm_scripts_env_prefix(pkg: &str) -> String {
    format!("npm_config_allow_scripts={pkg} npm_config_ignore_scripts=false npm_config_include=optional ")
}

#[cfg(not(target_os = "windows"))]
fn anchored_official_update_command(tool: &str, bin_path: &str) -> Option<String> {
    tool_spec(tool)
        .official_update_args
        .map(|args| format!("{} {args}", quote_path_if_spaced(bin_path)))
}

#[cfg(target_os = "windows")]
fn anchored_official_update_command(tool: &str, bin_path: &str) -> Option<String> {
    tool_spec(tool)
        .official_update_args
        .map(|args| format!("{} {args}", win_quote_path_for_batch(bin_path)))
}

/// Grok Build 原生安装的升级命令 = `<bin 绝对> update || <官方 installer>`。
///
/// **为什么唯独 native Grok 的 self-update 需要 fallback**（claude native / hermes 都没有）：
/// `grok update` 虽然是自包含 Rust 二进制的子命令，**却把 npm 当成自己的分发管道**——
/// 先 spawn `npm view @xai-official/grok version --json` 查最新版，再 spawn
/// `npm i -g @xai-official/grok@<version>` 安装，由该包的 `postinstall.js` 从平台 optional
/// 依赖里解出二进制、安置成 `~/.grok/bin/grok-<version>` 并 relink `grok`。而 `npm` 自身是
/// `#!/usr/bin/env node` 脚本 → **native 安装也隐式硬依赖 PATH 里同时有 `npm` + `node`**。
/// GUI 进程 PATH 由 launchd 给、`run_tool_lifecycle_silently` 又是非登录 `bash -c`，
/// nvm/homebrew 下的 node+npm 均不可见 → grok 内部 spawn 得到 ENOENT，只向用户抛出
/// 费解的 `Error: No such file or directory (os error 2)`（实测复现）。
///
/// **这是上游换了机制**：0.2.111 及更早版本自更新是直接下载二进制到 `~/.grok/downloads/`
/// （彼时 `is_grok_native_install` 假设的 "native = 不碰 npm" 成立），0.2.112 起改走上述 npm
/// 管道（落点随之从 `downloads/` 变为 `bin/`）。**副作用**：npm 全局包那一处安装是
/// `grok update` 自己装出来的，非用户手动所为，故 native 用户也会被 enumerate 到两处；
/// 两处由同一次 postinstall 同步，版本恒等。
///
/// 这正是 `anchored_command_from_paths` 那条"绝对路径 + 必要时把解释器目录放 PATH 首位"
/// 不变量没覆盖的第三类：**执行体自身既不需要解释器、也已用绝对路径，却在内部再 spawn
/// 第三方 CLI**。`login_shell_path` 的 PATH 注入已让绝大多数机器上的 primary 直接成功；
/// 这条 fallback 覆盖的是"这台机器根本没装 node"——用官方 installer 装的用户完全可能如此。
///
/// **fallback 必须是官方 installer，不能是 `npm i -g`**：后者与 primary **同源**——primary
/// 失败的两种现实原因（本机无 node；npm registry 指向未同步该 tarball 的镜像，见
/// npmmirror dist-tag 事故）都会让 npm fallback 一并失败，`||` 形同虚设。官方 installer
/// 是唯一 node-free 的独立路径（只需 `curl`，在 `/usr/bin`，窄 PATH 下可用），且落点同为
/// `~/.grok/bin`，锚定语义分毫不动 —— 真正的降级冗余要求 fallback 与 primary **失败模式不相关**。
///
/// **这条 fallback 还兼具第三重作用：修复上游锚点（勿在重构时丢掉）**。
/// grok 的更新路径由 `~/.grok/config.toml` 的 `[cli] installer` 决定（`npm` / `internal` /
/// `gh-release`），而官方 install.sh 会**无条件把该字段覆写为 `internal`**（其 awk 段落先插入
/// `installer = "internal"`、再跳过 `[cli]` 段里已有的 `installer`/`channel` 行）。于是：
/// 用户一旦因 install 端的 npm fallback 被切进 npm 模式（postinstall.js 会写 `installer = "npm"`
/// 并在每次 npm 更新时重写，自我巩固），只要 npm 路径出任何问题，这里的 `||` 就会把他拉回
/// node-free 的 internal 模式，并顺带修好 npm 模式漏更新的 `~/.grok/bin/agent` launcher。
/// **实测验证**（2026-07-30，窄 PATH + `installer = "npm"`）：primary 抛 `os error 2` → fallback
/// 接管 → 装上最新版 → config 写回 `internal` → agent 对齐 → `.zshrc` 幂等更新不重复。
/// ⇒ install 端保留 npm fallback 是安全的（它是 x.ai 不可达时的唯一退路，防火墙场景需要），
/// 其副作用由本链自愈；**把这里换成 npm fallback 会同时废掉降级冗余和这条自愈路径**。
fn prefers_official_update(tool: &str, shell: LifecycleCommandShell) -> bool {
    match shell {
        LifecycleCommandShell::Posix => tool == "claude",
        LifecycleCommandShell::WindowsBatch => tool == "claude",
    }
}

/// Codex 平台分发包损坏的自愈命令。Codex 的 npm 包是「主包 `@openai/codex`（纯 JS
/// launcher）+ 平台二进制 optional 依赖 `@openai/codex-<triple>`」的分发模式（同 esbuild/swc）。
/// 当平台二进制缺失时 codex 跑不起来——`enumerate_tool_installations` 跑 `--version` 会拿到
/// “Missing optional dependency” 的非 0 退出，标记 `runnable=false`。此状态下普通
/// `npm i -g @pkg@latest` 是 **no-op**：npm 视 optional 依赖缺失为非致命，reify 又认为主包已是
/// 最新（外加半损坏留下的空 nested `node_modules` 残骸强化「tree 已满足」判断），不会补回平台
/// 二进制。唯一实测可靠的修复是先 `uninstall` 清掉残骸、再 `install` 装回完整的主包 + 平台二进制
/// （实测输出 `added 2 packages`）。
///
/// 锚定到与 codex 入口同目录的 npm，并把该目录放到每条 npm 命令的 PATH 首位，使 npm
/// 的 `#!/usr/bin/env node` 能找到同一安装下的 node，不依赖 GUI 非登录进程的 PATH。
/// `|| true` 让 uninstall 失败（如 nvm 上对半损坏包静默返回非 0）不触发外层 `set -e`
/// 中止，但随后的 install 若失败仍会被 `set -e` 捕获并上报给前端 toast。
///
/// **仅对会锚定到 sibling npm 的 node 管理器来源（nvm/fnm/mise/homebrew npm）生效**：
/// `runnable=false` 是宽信号（权限 / node 版本 / 任意 `--version` 失败皆可触发），非 npm
/// 全局安装各有自己的二进制分发与修复方式，无脑套 npm uninstall+install 会出错——Homebrew
/// formula / cask（real 在 `Cellar/` 或 `Caskroom/`）本应 `brew upgrade`，npm 够不到它反而旁路装第二份 npm
/// 全局 codex；Volta/Bun 本应 `volta install`/`bun add`，且 `~/.bun/bin` 下没有 npm、
/// `sibling_bin` 会拼出不存在的路径；system/未知来源无可靠 sibling npm。这些来源一律返回
/// None，让上游继续走 source-specific 的 `anchored_command_from_paths`。白名单与
/// `package_manager_anchored_command_from_paths` 的 sibling-npm 分支对齐。
/// 刻意**不**额外用 `inst.error` 文本确认「确系缺二进制」：enumerate 只保留 stderr 末尾 4 行，
/// 而 codex.js 抛错的 "Missing optional dependency" 行会被尾部 node stack `at ...` 行挤出窗口
/// （实测用户原始错误即如此），强加该条件反而漏修真实缺包；对 npm 全局安装，uninstall+install
/// 对各类损坏都是合理且不会更糟的修复。
#[cfg(not(target_os = "windows"))]
fn codex_repair_command(bin_path: &str, real: &str) -> Option<String> {
    // brew formula / cask（real 在 Cellar 或 Caskroom）→ 不归 npm 管，交回 anchored 走 brew upgrade。
    // 官方独立安装同理：`CODEX_INSTALL_DIR` 可以指到 Homebrew / nvm 的 bin 目录，入口来源
    // 会被判成 homebrew / nvm，但真身在 standalone 发布包里，交回 anchored 重跑 installer。
    if is_brew_managed_path(real) || codex_standalone_install(bin_path, real).is_some() {
        return None;
    }
    // 只认会落到 sibling npm 的 node 管理器来源；volta/bun/system/未知交回 anchored。
    if !matches!(
        infer_install_source(Path::new(bin_path)),
        "nvm" | "fnm" | "mise" | "homebrew"
    ) {
        return None;
    }
    let pkg = "@openai/codex";
    let uninstall = anchored_npm_command(bin_path, &format!("uninstall -g {pkg}"))?;
    let install = anchored_npm_command(bin_path, &format!("i -g {pkg}@latest"))?;
    Some(format!("{uninstall} || true; {install}"))
}

/// Windows 暂不做平台分发自愈：Windows 上 codex 的破坏模式不同（EPERM 文件锁 / 版本 bump
/// 残留，见 openai/codex#21872、#19824），且 `.bat` 链的错误处理与 POSIX `set -e` 语义不同，
/// 需要单独设计；先在本问题实际发生的 POSIX 平台落地。返回 None → 上游走正常锚定命令。
#[cfg(target_os = "windows")]
fn codex_repair_command(_bin_path: &str, _real: &str) -> Option<String> {
    None
}

#[cfg(not(target_os = "windows"))]
fn package_manager_anchored_command_from_paths(
    tool: &str,
    bin_path: &str,
    real_target: &str,
) -> Option<String> {
    // Cask 必须先于 formula：两者互斥（真身不会同时落在 Caskroom 和 Cellar），
    // 但先拦 cask 能避免未来路径里同时出现这两个段时误走 formula。
    if let Some(cask) = brew_cask_from_path(real_target) {
        let brew = sibling_bin(bin_path, "brew")?;
        return Some(format!(
            "{} upgrade --cask {cask}",
            quote_path_if_spaced(&brew)
        ));
    }
    if let Some(formula) = brew_formula_from_path(real_target) {
        let brew = sibling_bin(bin_path, "brew")?;
        return Some(format!("{} upgrade {formula}", quote_path_if_spaced(&brew)));
    }
    let NpmPackage {
        name: pkg,
        install_args,
    } = npm_package_for_install(tool, bin_path, real_target)?;
    let source = infer_install_source(Path::new(bin_path));
    match source {
        "volta" => {
            let volta = sibling_bin(bin_path, "volta")?;
            return Some(format!("{} install {pkg}", quote_path_if_spaced(&volta)));
        }
        "bun" => {
            let bun = sibling_bin(bin_path, "bun")?;
            return Some(format!(
                "{} add -g {pkg}@latest",
                quote_path_if_spaced(&bun)
            ));
        }
        // 自带同级 npm 的 node 管理器：落到下面锚定到那处的 npm。
        "nvm" | "fnm" | "mise" | "homebrew" => {}
        // system / 未知来源通常没有同级 npm，不能拼 `<dir>/npm`。若工具有官方
        // self-update，上层会直接锚到 CLI 自身；否则返回 None 走静态兜底。
        _ => return None,
    }
    anchored_npm_command(bin_path, &format!("i -g {pkg}@latest{install_args}"))
}

/// 给定工具、原始 bin 路径（命令行命中的入口）、canonicalize 后的真身路径，
/// 推断"写回同一处"的锚定升级命令。**POSIX 版是纯函数（不碰 FS）**——真实 canonicalize
/// 由调用方做（`installs_anchored_command` 复用 enumerate 时算出的 `inst.real`),
/// 便于单测覆盖各包管理器分支。Windows 版同名函数因 sibling 扩展名歧义必须读 fs,
/// 是刻意保留的平台差异(详见 Windows 版本 doc)。
///
/// **关键不变量：返回的命令必须用绝对路径调用执行体；若执行体通过
/// `#!/usr/bin/env` 查找解释器，还必须把其同级 bin 目录显式放到 PATH 首位**。
/// 这条命令最终在 `run_tool_lifecycle_silently` 的非登录 `bash -c` 里执行——
/// GUI App 启动的进程 PATH 由 launchd / Windows Service / systemd 给,通常**不含**
/// `~/.local/bin` / `/opt/homebrew/bin` / `~/.volta/bin` 等用户级 bin 目录;而探测
/// 阶段 `try_get_version` 用的是 `$SHELL -lic`(登录+交互式,会读 .zshrc/.zprofile),
/// 两者 PATH 不对称。裸 `claude update` / `brew upgrade ...` 在 GUI 进程里大概率
/// `command not found`(exit 127)→ `set -e` 中止 → 用户看到失败 toast,锚定决策却
/// 已展示给用户"将写回原生那处"——欺骗性故障。
///
/// 判定顺序（命中即返回）：
/// ① Hermes → `<bin_path 绝对> update`;Hermes CLI 自己知道安装环境,避免 cc-switch
///    猜系统 `python3`/`python` 时撞上 Python 版本或 pyenv shim 问题。
/// ② Claude / Grok 原生安装器 → `<bin_path 绝对> update`；
///    bin_path 指向 launcher,launcher 内部 dispatch update 子命令。它不归 npm 管,
///    且在 PATH 里比 nvm/homebrew 更靠前,用 npm 升级会装到别处且被原生那份遮蔽。
///    MiniMax Code 的脚本安装同理不归全局 npm 管,但 `mcode update` 非 TTY 下不安装
///    (见 `official_update_args` 上方注释),改为带 `MCODE_INSTALL_DIR` 重跑官方 installer。
///    Codex 独立安装器同理:`codex update` 断网时假成功(见 `CODEX_INSTALL_UNIX`),
///    改为带 `CODEX_INSTALL_DIR` / `CODEX_HOME` 重跑官方 installer。
/// ③ Homebrew formula / cask（真身在 `Cellar/<formula>/` 或 `Caskroom/<token>/`）
///    → `<bin_path 同目录>/brew upgrade [--cask] <name>`；由 Homebrew 拥有,避免
///    self-update 或 sibling npm 改动包管理器管理的安装。
/// ④ 其余支持官方自升级的工具 → `<bin_path 绝对> update/upgrade || <原锚定包管理器命令>`；
///    Codex 的 self-update 只在部分 release 可用,所以保留 npm/brew/bun/volta fallback。
/// ⑤ 不支持官方自升级的 npm 全局包(例如 Gemini CLI，以及非 native 的 Grok Build) → 锚定到
///    "那处 bin 目录的 npm"。
#[cfg(not(target_os = "windows"))]
pub(super) fn anchored_command_from_paths(
    tool: &str,
    bin_path: &str,
    real_target: &str,
) -> Option<String> {
    let real_lower = real_target.to_ascii_lowercase();

    // Antigravity 原生二进制自升级（Homebrew cask 也标了 auto_updates，`brew upgrade` 默认跳过它）。
    if tool == "agy" {
        return anchored_official_update_command(tool, bin_path);
    }
    if tool == "claude"
        && (real_lower.contains("/.local/share/claude/")
            || real_lower.contains("/claude/versions/"))
    {
        return anchored_official_update_command(tool, bin_path);
    }
    if tool == "codex" {
        if let Some(install) = codex_standalone_install(bin_path, real_target) {
            return Some(codex_installer_update_command(&install));
        }
    }
    let package_command = package_manager_anchored_command_from_paths(tool, bin_path, real_target);
    if is_brew_managed_path(real_target) {
        return package_command;
    }
    if prefers_official_update(tool, LifecycleCommandShell::Posix) {
        let mut update = anchored_official_update_command(tool, bin_path)?;
        let npm_scripts_package = (tool == "claude").then_some("@anthropic-ai/claude-code");
        if let Some(pkg) = npm_scripts_package {
            if real_lower.contains(&format!("/node_modules/{pkg}/")) {
                update = format!("{}{update}", npm_scripts_env_prefix(pkg));
            }
        }
        return Some(match package_command {
            Some(fallback) => chain_update_commands(update, fallback, LifecycleCommandShell::Posix),
            None => update,
        });
    }
    package_command
}

#[cfg(target_os = "windows")]
fn package_manager_anchored_command_from_paths(tool: &str, bin_path: &str) -> Option<String> {
    if let Some(app) = scoop_shim_app(bin_path) {
        return scoop_update_command(bin_path, &app);
    }

    let NpmPackage {
        name: pkg,
        install_args,
    } = npm_package_for_install(tool, bin_path, bin_path)?;

    match infer_install_source(Path::new(bin_path)) {
        "volta" => {
            let volta = sibling_bin_with_ext(bin_path, "volta", &["exe", "cmd"])?;
            Some(format!(
                "{} install {pkg}",
                win_quote_path_for_batch(&volta)
            ))
        }
        "pnpm" => {
            let pnpm = sibling_bin_with_ext(bin_path, "pnpm", &["cmd", "exe"])?;
            Some(format!(
                "{} add -g {pkg}@latest",
                win_quote_path_for_batch(&pnpm)
            ))
        }
        // 兜底 = npm 类:Scoop / Chocolatey / winget / nvm-windows / MS Store nodejs /
        // system / 任何识别不到专属来源的 → sibling npm.cmd。
        _ => {
            let npm = sibling_bin_with_ext(bin_path, "npm", &["cmd", "exe"])?;
            Some(format!(
                "{} i -g {pkg}@latest{install_args}",
                win_quote_path_for_batch(&npm),
            ))
        }
    }
}

/// Windows 版锚定命令生成。对平台确认可静默运行的工具优先使用官方 CLI 自升级；
/// 对 npm/Volta/pnpm 这类可确认写回位置的安装，再接一个包管理器 fallback。不存在 brew/bun/claude-native
/// (Windows 没 Homebrew、Bun for Windows 仍 preview；Grok native 使用 PowerShell installer)。
/// Scoop/Chocolatey/winget/nvm-windows/MS Store node 都归 npm 类——它们都只是"如何装
/// node"的不同入口,全局包真正的 idiom 仍是 sibling `npm.cmd`。
///
/// **与 POSIX 版的语义差异**:POSIX 版是纯函数(不碰 fs),Windows 版通过
/// `sibling_bin_with_ext` 读 fs 来探明扩展名(`.cmd` vs `.exe`)——Node installer
/// 装 `.cmd`、Volta 装 `.exe`,纯字符串拼接无法消歧。这一平台差异**被刻意保留**:
/// 测试用 tempdir 隔离 fs,生产侧 TOCTOU 是 by design(见 `sibling_bin_with_ext` doc)。
///
/// `real_target` 维持与 POSIX 版的签名对称，并辅助识别 Grok native。若未来加 Scoop
/// persist 锚定(scoop 装的工具真身在 `<scoop_root>/persist/<app>/...`),也从这里取真身。
///
/// **关键不变量同 POSIX 版:返回的命令必须用绝对路径,不依赖 PATH**。Windows GUI
/// 进程 PATH 由 Service Control Manager / explorer.exe 给,通常不含用户 `%LOCALAPPDATA%`
/// 下的 Volta/pnpm 路径;`$SHELL -lic` 的探测时 PATH 与执行时 PATH 不对称。
///
/// 判定顺序(命中即返回):
/// ① hermes / Grok native → `<bin_path> update`;CLI 自己处理安装环境。
///    MiniMax Code 脚本安装 → 带 `MCODE_INSTALL_DIR` 重跑官方 PowerShell installer。
///    Codex 独立安装 → 带 `CODEX_INSTALL_DIR` / `CODEX_HOME` 重跑官方 PowerShell installer。
/// ② 支持官方自升级且 Windows 可安全静默执行的工具 → `<bin_path> update/upgrade || call <包管理器 fallback>`。
/// ③ 其余 npm 工具 → sibling `npm.cmd`/`.exe` i -g <pkg>@latest。
///
/// 包管理器 fallback 的 sibling 探测都通过 `sibling_bin_with_ext`(碰 fs):该处无候选
/// 扩展名存在时,支持官方自升级的工具仍返回 `<bin_path> update/upgrade`,其余工具
/// 才返 None 让上游兜回静态命令、`anchored=false`。
#[cfg(target_os = "windows")]
pub(super) fn anchored_command_from_paths(
    tool: &str,
    bin_path: &str,
    real_target: &str,
) -> Option<String> {
    if let Some(app) = scoop_shim_app(bin_path) {
        return scoop_update_command(bin_path, &app);
    }

    // Antigravity 原生二进制自升级（Homebrew cask 也标了 auto_updates，`brew upgrade` 默认跳过它）。
    if tool == "agy" {
        return anchored_official_update_command(tool, bin_path);
    }
    if tool == "codex" {
        if let Some(install) = codex_standalone_install(bin_path, real_target) {
            return Some(codex_installer_update_command(&install));
        }
    }
    let package_command = package_manager_anchored_command_from_paths(tool, bin_path);
    if prefers_official_update(tool, LifecycleCommandShell::WindowsBatch) {
        let update = anchored_official_update_command(tool, bin_path)?;
        return Some(match package_command {
            Some(fallback) => {
                chain_update_commands(update, fallback, LifecycleCommandShell::WindowsBatch)
            }
            None => update,
        });
    }
    package_command
}

/// 基于已枚举的安装列表生成锚定升级命令（复用 enumerate 结果，避免二次探测）。
/// 读取 enumerate 时已 canonicalize 写入的 `inst.real`,**不再二次 canonicalize**——
/// 既消除冗余 syscall,也闭合"enumerate 与 anchor 看到同一真身"的一致性边界
/// (两次 canonicalize 之间 symlink 被换会让锚定指向不同真身)。
///
/// 全平台共用——`anchored_command_from_paths` 自身是 cfg 二选一(POSIX 五分支 /
/// Windows 三分支),这里只负责取默认那处 + 转发。
pub(super) fn installs_anchored_command(
    tool: &str,
    installs: &[ToolInstallation],
) -> Option<String> {
    let inst = default_install(installs)?;
    if inst.source == "vscode" {
        return None;
    }
    let real = inst.real.to_string_lossy();
    // Codex 平台分发包损坏自愈：主包在但平台二进制缺失时 codex 跑不起来
    // （runnable=false），此时正常锚定的 `npm i -g @latest` 是 no-op 修不好——改用
    // uninstall+install 重装补回平台二进制。**但仅限会锚定到 sibling npm 的 node 管理器
    // 来源**（codex_repair_command 内按 source/real 收窄，brew/volta/bun/system 交回下方
    // source-specific 锚定，避免误用 npm 重装）。runnable=true 的正常升级也走下方普通锚定
    // 路径（且因 codex 不在 prefers_official_update，不会再跑会假成功掩盖损坏的 `codex update`）。
    // 只认 `--version` 真的退出报错：探测超时 / 启动失败的那处可能是好的，先卸载再装
    // 一旦装失败就把旧版丢了；普通 `npm i -g` 失败时 npm 会回滚、旧版还在。
    if tool == "codex" && !inst.runnable && inst.exited_with_error {
        if let Some(cmd) = codex_repair_command(&inst.path, &real) {
            return Some(cmd);
        }
    }
    anchored_command_from_paths(tool, &inst.path, &real)
}

/// 静态命令（= 平台可安全静默执行的官方 CLI 自升级 || `npm i -g <pkg>@latest` /
/// 官方 installer）。锚定探不到默认安装时回退到它；npm fallback 仍等同于
/// "装到 PATH 第一个 npm"的旧行为。
fn static_fallback_command_for(tool: &str, action: ToolLifecycleAction) -> String {
    tool_action_shell_command(tool, action).unwrap_or_default()
}

pub(super) fn static_fallback_command(tool: &str) -> String {
    static_fallback_command_for(tool, ToolLifecycleAction::Update)
}

/// 升级命令的解析结果。plan（前端确认 / 展示）与 execute（真正执行）共用
/// `resolve_update_command`，保证两边判定一致。
#[derive(Debug, PartialEq, Eq)]
pub(super) enum UpdateCommand {
    /// 锚定到命令行实际命中的那处。
    Anchored(String),
    /// 定位不到默认那处，或那处认不出渠道但可能归 npm 管（asdf/nodenv shim 等脚本）
    /// → 静态命令，保持旧行为。
    Static(String),
    /// 默认那处是原生可执行文件且不在 `node_modules` 里：不归 npm 管，也认不出是哪个
    /// 安装器装的（winget、Scoop、Nix、手动下载的二进制……）。退回裸 `npm i -g` 只会
    /// 另装一份 npm 版——要么被原生那份遮蔽、版本号不动，要么反过来顶替它（#7650），
    /// 所以不执行，由前端提示用户用原来的安装方式升级。
    Unmanaged,
}

/// 指定副本只能原地升级。默认更新使用的裸命令和失败后重装都可能写到另一处。
pub(super) fn plan_selected_tool_update(
    tool: &str,
    inst: &ToolInstallation,
) -> Option<ToolUpdatePlan> {
    #[cfg(target_os = "windows")]
    if wsl_distro_for_tool(tool).is_some() {
        return None;
    }
    let real = inst.real.to_str()?;
    if !inst.runnable
        || !parse_semver(inst.version.as_deref()?)?.1.is_empty()
        || matches!(inst.source.as_str(), "vscode" | "desktop" | "wsl")
        || [inst.path.as_str(), real].iter().any(|path| {
            let normalized = path.replace('\\', "/").to_ascii_lowercase();
            crate::vscode_cli::is_vscode_managed_path(Path::new(path))
                || normalized.contains("/.gemini/bin/")
                || normalized.contains(".app/contents/")
                || (tool == "codex"
                    && normalized.contains("/openai/codex/bin/")
                    && !normalized.contains("/programs/openai/codex/bin/"))
        })
    {
        return None;
    }
    let plan = |source: &str, command, real_path: &str| ToolUpdatePlan {
        tool: tool.into(),
        path: inst.path.clone(),
        real_path: real_path.into(),
        version: inst.version.clone(),
        source: source.into(),
        command,
    };
    #[cfg(target_os = "windows")]
    if Path::new(&inst.path)
        .with_extension("shim")
        .try_exists()
        .ok()?
    {
        let (target, command) = selected_scoop_update(inst)?;
        return Some(plan("scoop", command, target.to_str()?));
    }
    let (source, command) = selected_update_command(tool, inst, real)?;
    Some(plan(source, command, real))
}

/// 入口是 shim.exe 的副本；一次读取 .shim，同时确定升级命令和 current 指向的文件。
#[cfg(target_os = "windows")]
fn selected_scoop_update(inst: &ToolInstallation) -> Option<(PathBuf, String)> {
    let launcher = Path::new(&inst.path);
    let text = std::fs::read_to_string(launcher.with_extension("shim")).ok()?;
    let path = scoop_target_from_shim_text(&text)?;
    let app = scoop_app_from_target(&path)?;
    if !app.chars().next()?.is_ascii_alphanumeric()
        || !app
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return None;
    }
    let root = std::env::var_os("SCOOP")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::config::get_home_dir().join("scoop"));
    let package = root.join("apps").join(&app);
    if !launcher.extension()?.eq_ignore_ascii_case("exe")
        || Path::new(&path) != package.join("current").join(launcher.file_name()?)
    {
        return None;
    }
    let target = Path::new(&path).canonicalize().ok()?;
    let root = root.canonicalize().ok()?;
    let shims = root.join("shims");
    let manager = sibling_bin_with_ext(&inst.path, "scoop", &["cmd", "exe"])?;
    if launcher.canonicalize().ok()? != inst.real
        || inst.real.parent()? != shims
        || !inst.real.is_file()
        || Path::new(&manager).canonicalize().ok()?.parent()? != shims
        || !target.is_file()
        || !target.starts_with(root.join("apps").join(&app))
    {
        return None;
    }
    Some((
        target,
        format!("{} update {app}", win_quote_path_for_batch(&manager)),
    ))
}

fn selected_update_command(
    tool: &str,
    inst: &ToolInstallation,
    real: &str,
) -> Option<(&'static str, String)> {
    use tool_uninstall::quote;
    #[cfg(not(target_os = "windows"))]
    if is_brew_managed_path(real) {
        let (brew, flag, token) = tool_uninstall::verified_brew(tool, real).ok()??;
        let greedy = if tool == "agy" { " --greedy" } else { "" };
        return Some((
            "homebrew",
            format!("{} upgrade {flag}{greedy} {}", quote(&brew), quote(token)),
        ));
    }
    if tool_uninstall::known_native_install(tool, inst) {
        let command = if tool == "codex" {
            codex_installer_update_command(&codex_standalone_install(&inst.path, real)?)
        } else {
            format!(
                "{} {}",
                quote(&inst.path),
                tool_spec(tool).official_update_args?
            )
        };
        return Some(("native", command));
    }
    let (package, prefix, npm) = tool_uninstall::verified_npm(tool, inst)?;
    let target = format!("{package}@latest{}", tool_spec(tool).npm_install_args);
    Some((
        "npm",
        tool_uninstall::npm_command(&npm, &prefix, "i", &target),
    ))
}

pub(super) fn matching_tool_update_plan(
    tool: &str,
    installs: &[ToolInstallation],
    confirmed: &ToolUpdatePlan,
) -> Result<ToolUpdatePlan, String> {
    installs
        .iter()
        .find(|inst| inst.path == confirmed.path)
        .and_then(|inst| plan_selected_tool_update(tool, inst))
        .filter(|current| current == confirmed)
        .ok_or_else(|| "所选安装已变化或无法确认归属，请重新检查并确认升级。".into())
}

pub(super) fn resolve_update_command(tool: &str, installs: &[ToolInstallation]) -> UpdateCommand {
    let default = default_install(installs);
    if default.is_some_and(|inst| inst.source == "vscode") {
        return UpdateCommand::Unmanaged;
    }
    if let Some(command) = installs_anchored_command(tool, installs) {
        return UpdateCommand::Anchored(command);
    }
    if default.is_some_and(is_unmanaged_native_install) {
        return UpdateCommand::Unmanaged;
    }
    UpdateCommand::Static(static_fallback_command(tool))
}

/// 只认「原生可执行文件 + 真身不在 `node_modules` 里」。npm 全局包的真身都在
/// `node_modules/<pkg>/` 下（多为 JS 入口，个别包把原生二进制放在包内）；asdf / nodenv
/// 的 shim、Windows npm 的 `.cmd` 是文本脚本，都不算——它们背后可能正是 npm 全局包，
/// 拒绝会误伤，保持旧的静态命令。
fn is_unmanaged_native_install(inst: &ToolInstallation) -> bool {
    let real = inst
        .real
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    !real.contains("/node_modules/") && is_native_executable(&inst.real)
}

/// 按文件头识别原生可执行文件：ELF、Mach-O（单架构 / universal）、Windows PE。
pub(super) fn is_native_executable(path: &Path) -> bool {
    use std::io::Read;

    let mut magic = [0u8; 4];
    let read = std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut magic));
    if read.is_err() {
        return false;
    }
    matches!(
        magic,
        [0x7f, b'E', b'L', b'F']
            | [0xcf, 0xfa, 0xed, 0xfe]
            | [0xce, 0xfa, 0xed, 0xfe]
            | [0xfe, 0xed, 0xfa, 0xcf]
            | [0xfe, 0xed, 0xfa, 0xce]
            | [0xca, 0xfe, 0xba, 0xbe]
    ) || magic.starts_with(b"MZ")
}

/// 执行路径的兜底报错。正常流程里前端已按 probe 的 `unmanaged` 跳过该工具并给出
/// 本地化提示；只有 probe 失败、前端直接执行时才会走到这里。
fn unmanaged_update_error(tool: &str, installs: &[ToolInstallation]) -> String {
    let default = default_install(installs);
    let path = default.map(|inst| inst.path.as_str()).unwrap_or_default();
    if default.is_some_and(|inst| inst.source == "vscode") {
        return format!(
            "{} at {path} is bundled with VS Code; update the VS Code extension or VS Code itself instead",
            tool_spec(tool).display_name
        );
    }
    format!(
        "{} at {path} was not installed by npm or a recognized installer; update it the way it was installed",
        tool_spec(tool).display_name
    )
}

/// 新装(install)的命令:对有官方 installer 的工具走「上游推荐 || npm 兜底」短路链,
/// 其余工具透传到 install 静态命令。update fallback 会在平台可安全静默执行时
/// 优先跑官方 CLI 自升级,但 install 端不能先跑 `tool update`,
/// 否则“未安装时安装”的路径会多一次无效失败。
///
/// 设计理由:
/// - install 没有锚点可言(从无到有),但**有"上游推荐方式"这一事实** ——
///   Anthropic、xAI 和 SST(OpenCode)都已将自家 native installer 列为首推、把 npm 列为替代方式。
///   把这层认知补进来,让 install 表与 update 端的锚定决策树共用同一份"上游事实"。
/// - Hermes 使用官方 installer,避免用系统 Python/pip 安装时踩 Python >=3.11 与 pyenv
///   `python` shim 问题;更新路径若能锚定已安装 CLI,则走 `<hermes> update`。
///   **Hermes 没有 npm 包,install 端不享受 `||` 降级**——上游 installer 不可达就只能等。
/// - 对**有 npm 包**的工具(claude/grok/opencode/mcode),短路链(POSIX `||`)保证官方脚本不可达/
///   防火墙拦截时仍能装上,降级到裸 `npm i -g`。官方脚本本身不用 pipe,
///   所以这条路径在 WSL 的 `sh -c` 子 shell 中也不依赖外层 `pipefail`。
/// - Windows 上 Claude/OpenCode 原生不启用（对应 installer 都是 bash 脚本）；Grok
///   与 MiniMax Code 使用官方 PowerShell installer，并同样保留 npm fallback。WSL 作为 Linux 环境
///   复用这套 POSIX 安装优先级。
fn installer_with_npm_fallback(installer: &str, tool: &str) -> String {
    match tool_spec(tool).npm_install_command() {
        Some(npm) => {
            chain_update_commands(installer.to_string(), npm, LifecycleCommandShell::Posix)
        }
        None => installer.to_string(),
    }
}

fn posix_install_command_for(tool: &str) -> String {
    match tool {
        "claude" => installer_with_npm_fallback(CLAUDE_INSTALL_UNIX, tool),
        "agy" => AGY_INSTALL_UNIX.to_string(),
        _ => static_fallback_command_for(tool, ToolLifecycleAction::Install),
    }
}

#[cfg(not(target_os = "windows"))]
fn install_command_for(tool: &str) -> String {
    posix_install_command_for(tool)
}

/// 计算某工具的升级命令与"是否需确认"。全平台共用一份:
/// - **Windows + WSL 工具**(override 是 `\\wsl$\<distro>\...` UNC 路径)的升级规划
///   始终走 POSIX 静态命令、不锚定:锚定命令是 Windows 主机绝对路径,跨 `wsl.exe`
///   边界进入 distro 文件系统后完全无效;且 `enumerate_tool_installations` 不参与
///   WSL 文件系统、锚定无锚点。这一类显式短路到 `(unix_static, false, false)`,
///   前端不会弹确认。
///   **必须用 `wsl_tool_action_shell_command`(unix 版)而非 `static_fallback_command`**
///   ——后者读 `tool_action_shell_command`,Windows target 给 hermes 返回 PowerShell
///   installer,跨 wsl.exe 后不适用;`build_tool_action_line` 的 WSL 分支也用同一 wrapper,
///   保证 plan 展示给前端的命令与实际执行落 .bat 的命令一致。
/// - 其他平台与 Windows 原生工具走 `resolve_update_command`:命中 → 锚定;
///   None(无默认 / sibling 不存在等)→ 静态兜底、`anchored=false`,
///   前端据此给"默认入口无法确定"诚实文案;默认那处是认不出渠道的原生可执行文件
///   → `Unmanaged`,前端跳过并提示用原安装方式升级。
/// 会参与命令行 PATH 竞争的安装集合：排除非 PATH 默认的 VS Code 插件/内置安装，
/// 避免“独立 CLI + VS Code 插件并存”触发误报冲突或冗余升级确认弹窗。
fn competing_installs(installs: &[ToolInstallation]) -> Vec<&ToolInstallation> {
    installs
        .iter()
        .filter(|i| i.source != "vscode" || i.is_path_default)
        .collect()
}

pub(super) fn plan_command_for(tool: &str, installs: &[ToolInstallation]) -> (UpdateCommand, bool) {
    #[cfg(target_os = "windows")]
    {
        if wsl_distro_for_tool(tool).is_some() {
            let cmd = wsl_tool_action_shell_command(tool, ToolLifecycleAction::Update)
                .unwrap_or_default();
            return (UpdateCommand::Static(cmd), false);
        }
    }
    let needs_confirmation = competing_installs(installs).len() >= 2;
    (resolve_update_command(tool, installs), needs_confirmation)
}

/// 多处安装是否构成"真冲突"：≥2 处会竞争命令行的安装，且(版本分歧 或 有的能跑有的跑不起来)。
/// 同版本装两份且都能跑不算冲突（不打扰用户）。诊断展示据此判定。
pub(super) fn is_conflicting(installs: &[ToolInstallation]) -> bool {
    let competing = competing_installs(installs);
    if competing.len() < 2 {
        return false;
    }
    let distinct_versions: std::collections::HashSet<&Option<String>> =
        competing.iter().map(|i| &i.version).collect();
    let runnable_mixed =
        competing.iter().any(|i| i.runnable) && competing.iter().any(|i| !i.runnable);
    distinct_versions.len() > 1 || runnable_mixed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_tools_lifecycle_invariants() {
        let requested = vec![
            "unsupported".to_string(),
            "codex".to_string(),
            "agy".to_string(),
        ];
        let normalized = normalize_requested_tools(&requested);
        assert!(normalized.contains(&"codex") && normalized.contains(&"agy"));
        assert!(!normalized.contains(&"unsupported"));

        for tool in TOOLS.iter() {
            let id = tool.id;
            let posix_install = posix_install_command_for(id);
            assert!(!posix_install.is_empty(), "{id}: empty POSIX install");
            let posix_primary = posix_install.split("||").next().unwrap_or_default();
            assert!(
                !posix_primary.contains('|'),
                "{id}: POSIX installer must not depend on pipefail pipe: {posix_install}"
            );
            assert!(
                !posix_install.contains("pip"),
                "{id}: POSIX install must not invoke pip: {posix_install}"
            );

            let update = static_fallback_command(id);
            assert!(!update.is_empty(), "{id}: empty update fallback");
            #[cfg(not(target_os = "windows"))]
            assert!(
                !update.contains("pip"),
                "{id}: update fallback must not invoke pip: {update}"
            );

            #[cfg(not(target_os = "windows"))]
            let shell = LifecycleCommandShell::Posix;
            #[cfg(target_os = "windows")]
            let shell = LifecycleCommandShell::WindowsBatch;

            if !prefers_official_update(id, shell) && !matches!(id, "hermes" | "agy") {
                assert!(
                    !update.starts_with(&format!("{id} update"))
                        && !update.starts_with(&format!("{id} upgrade")),
                    "{id}: unsupported self-update leaked into fallback: {update}"
                );
            }

            #[cfg(target_os = "windows")]
            {
                let win_install = static_fallback_command_for(id, ToolLifecycleAction::Install);
                assert!(!win_install.is_empty(), "{id}: empty Windows install");
                if id == "hermes" {
                    assert!(
                        !update.contains("call powershell"),
                        "hermes powershell fallback must not use batch `call`: {update}"
                    );
                }
                for cmd in [&win_install, &update] {
                    if cmd.contains("powershell") {
                        let (prefix, _) = cmd.split_once("-EncodedCommand ").unwrap_or_else(|| {
                            panic!("{id}: PowerShell installer must use -EncodedCommand: {cmd}")
                        });
                        assert!(
                            !prefix.contains("-Command") && !prefix.contains("pip"),
                            "{id}: PowerShell prefix invalid: {cmd}"
                        );
                    } else {
                        assert!(
                            !cmd.contains("pip"),
                            "{id}: Windows command must not invoke pip: {cmd}"
                        );
                    }
                }
                for action in [ToolLifecycleAction::Install, ToolLifecycleAction::Update] {
                    let wsl = wsl_tool_action_shell_command(id, action)
                        .unwrap_or_else(|| panic!("{id}: missing WSL command"));
                    assert!(
                        !wsl.contains("powershell")
                            && !wsl.contains("|| call ")
                            && !wsl.contains("pip"),
                        "{id}: WSL command leaked Windows syntax or pip: {wsl}"
                    );
                }
            }
        }
    }

    #[test]
    fn parent_dir_extracts_rightmost_separator() {
        for (input, expected) in [
            ("/Users/me/.volta/bin/codex", "/Users/me/.volta/bin"),
            (
                r"C:\Users\me\AppData\Local\Volta\bin\codex.exe",
                r"C:\Users\me\AppData\Local\Volta\bin",
            ),
            (
                r"C:\Users\me/Code/openclaw\codex.cmd",
                r"C:\Users\me/Code/openclaw",
            ),
            ("codex", ""),
            ("/codex", ""),
            (r"\codex", ""),
        ] {
            assert_eq!(parent_dir(input), expected, "{input}");
        }
    }

    #[test]
    fn codex_standalone_detection() {
        assert_eq!(
            codex_standalone_install(
                "/Users/me/.local/bin/codex",
                "/Users/me/.codex/packages/standalone/releases/0.157.0-aarch64-apple-darwin/bin/codex",
            ),
            Some(CodexStandaloneInstall {
                install_dir: "/Users/me/.local/bin".to_string(),
                codex_home: Some("/Users/me/.codex".to_string()),
            })
        );
        // Windows `\\?\` & `\\?\UNC\` verbatim prefixes are restored before passing to installer.
        assert_eq!(
            codex_standalone_install(
                r"C:\Users\Me\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe",
                r"\\?\C:\Users\Me\.Codex\Packages\Standalone\releases\0.157.0-x86_64-pc-windows-msvc\bin\codex.exe",
            ),
            Some(CodexStandaloneInstall {
                install_dir: r"C:\Users\Me\AppData\Local\Programs\OpenAI\Codex\bin".to_string(),
                codex_home: Some(r"C:\Users\Me\.Codex".to_string()),
            })
        );
        assert_eq!(
            codex_standalone_install(
                r"\\server\share\bin\codex.exe",
                r"\\?\UNC\server\share\cx\packages\standalone\current\bin\codex.exe",
            )
            .and_then(|install| install.codex_home),
            Some(r"\\server\share\cx".to_string())
        );
        let default_win_bin = r"C:\Users\me\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe";
        assert_eq!(
            codex_standalone_install(default_win_bin, default_win_bin),
            Some(CodexStandaloneInstall {
                install_dir: r"C:\Users\me\AppData\Local\Programs\OpenAI\Codex\bin".to_string(),
                codex_home: None,
            })
        );
        for (bin, real) in [
            (
                "/Users/me/.nvm/versions/node/v22.19.0/bin/codex",
                "/Users/me/.nvm/versions/node/v22.19.0/lib/node_modules/@openai/codex/bin/codex.js",
            ),
            (
                "/opt/homebrew/bin/codex",
                "/opt/homebrew/Caskroom/codex/0.157.0/bin/codex",
            ),
            (
                "/Users/me/.local/bin/codex",
                "/Users/me/.codex/packages/app-server-daemon/current/bin/codex",
            ),
            (
                r"C:\Users\me\AppData\Roaming\npm\codex.cmd",
                r"C:\Users\me\AppData\Roaming\npm\codex.cmd",
            ),
        ] {
            assert_eq!(codex_standalone_install(bin, real), None, "{bin}");
        }
    }

    #[test]
    fn unmanaged_update_error_reports_vscode_managed_guidance() {
        let vscode_install = ToolInstallation {
            path: r"C:\Users\me\.vscode\extensions\anthropic.claude-code-2.1.346-win32-x64\resources\native-binary\claude.exe".into(),
            version: Some("2.1.346".into()),
            runnable: true,
            error: None,
            exited_with_error: false,
            source: "vscode".into(),
            is_path_default: false,
            real: PathBuf::from(r"C:\Users\me\.vscode\extensions\anthropic.claude-code-2.1.346-win32-x64\resources\native-binary\claude.exe"),
        };
        let err = unmanaged_update_error("claude", &[vscode_install]);
        assert!(err.contains("bundled with VS Code"), "{err}");
    }

    /// `.shim` 解析：scoop 复制的 shim.exe 与它同名同目录的那份文本文件。清单覆盖
    /// 引号 / 无引号、CRLF、BOM、`args =` 行、scoop 根目录自身含 `apps` 段、app 名与
    /// 命令名不同，以及认不出的形态（认不出必须返回 None，不许猜）。
    #[test]
    fn scoop_app_parsed_from_shim_text() {
        let cases: [(&str, Option<&str>); 12] = [
            // scoop 当前写法：一行 `path = "<真身>"`，引号内经 current junction 指向版本目录
            (
                "path = \"D:\\settings\\Scoop\\apps\\claude-code\\current\\claude.exe\"\r\n",
                Some("claude-code"),
            ),
            // PowerShell 5.1 的 Set-Content -Encoding UTF8 会带 BOM（旧版本 scoop）
            (
                "\u{feff}path = \"C:\\scoop\\apps\\codex\\current\\codex.exe\"\r\n",
                Some("codex"),
            ),
            // `scoop shim add` / 带参数的 shim 会多一行 `args = ...`
            (
                "path = \"C:/scoop/apps/pi-coding-agent/current/pi.exe\"\r\nargs = --foo\r\n",
                Some("pi-coding-agent"),
            ),
            // 无引号
            (
                "path = D:\\scoop\\apps\\oh-my-pi\\current\\omp.exe\n",
                Some("oh-my-pi"),
            ),
            // app 名与命令名不同（实测 opencode2 / oh-my-pi / claude-code）
            (
                "path = \"D:\\scoop\\apps\\opencode2\\current\\opencode.exe\"\r\n",
                Some("opencode2"),
            ),
            // scoop 根目录自己就叫 apps：只能认 `<app>` 后紧跟 current 的那个窗口
            (
                "path = \"D:\\apps\\Scoop\\apps\\oh-my-pi\\current\\omp.exe\"\r\n",
                Some("oh-my-pi"),
            ),
            // 目录形态（shim 指向 current 本身）
            (
                "path = \"D:\\scoop\\apps\\gemini-cli\\current\"\r\n",
                Some("gemini-cli"),
            ),
            // 版本目录 / NO_JUNCTION 布局：没有 current 段，认不出就交回既有判定
            (
                "path = \"D:\\scoop\\apps\\codex\\0.170.0\\codex.exe\"\r\n",
                None,
            ),
            // npm 全局包的入口：不是 scoop app
            (
                "path = \"C:\\Users\\me\\AppData\\Roaming\\npm\\codex.cmd\"\r\n",
                None,
            ),
            // scoop 自带 node 下 npm i -g 的入口：解析只能说「文件属于 apps\nodejs24」，
            // 真正拦住它的是 `scoop_shim_app` 要求同名 `.shim` 存在（见 fs 测试）。
            (
                "path = \"D:\\scoop\\apps\\nodejs24\\current\\bin\\dsh.cmd\"\r\n",
                Some("nodejs24"),
            ),
            // 只有 args 行 / 空内容
            ("args = --foo\r\n", None),
            ("", None),
        ];
        for (text, expected) in cases {
            assert_eq!(
                scoop_app_from_shim_text(text).as_deref(),
                expected,
                "{text:?}"
            );
        }
        // `pathology = x` 不能当成 path 行
        assert_eq!(scoop_app_from_shim_text("pathology = x\n"), None);
    }

    #[cfg(target_os = "windows")]
    mod windows {
        use super::super::*;
        /// 造一个 scoop 布局：`<root>\shims\<cmd>.exe`（MZ 头，等同 scoop 复制的 shim.exe）
        /// 加同名的 `.shim` 与 sibling `npm.cmd`（scoop 的 node app 会留下它）。scoop 只给
        /// exe 目标写 `.shim`（lib/core.ps1 的 shim 函数），内容一行 `path = "<真身>"`，
        /// 真身形如 `<root>\apps\<app>\current\<cmd>.exe`。
        fn setup_scoop_shim(
            app: &str,
            cmd: &str,
            with_scoop_cli: bool,
        ) -> (tempfile::TempDir, String, String) {
            let dir = tempfile::tempdir().unwrap();
            let shims = dir.path().join("shims");
            std::fs::create_dir_all(&shims).unwrap();
            let launcher = shims.join(format!("{cmd}.exe"));
            std::fs::write(&launcher, [0x4d, 0x5a, 0x90, 0x00]).unwrap();
            let target = dir
                .path()
                .join("apps")
                .join(app)
                .join("current")
                .join(format!("{cmd}.exe"));
            std::fs::write(
                shims.join(format!("{cmd}.shim")),
                format!("path = \"{}\"\r\n", target.display()),
            )
            .unwrap();
            std::fs::write(shims.join("npm.cmd"), "").unwrap();
            let scoop = shims.join("scoop.cmd");
            if with_scoop_cli {
                std::fs::write(&scoop, "").unwrap();
            }
            (
                dir,
                launcher.to_string_lossy().to_string(),
                scoop.to_string_lossy().to_string(),
            )
        }

        fn tool_install(path: &str) -> ToolInstallation {
            ToolInstallation {
                path: path.to_string(),
                version: Some("1.0.0".to_string()),
                runnable: true,
                error: None,
                exited_with_error: false,
                source: infer_install_source(Path::new(path)).to_string(),
                is_path_default: true,
                real: Path::new(path).to_path_buf(),
            }
        }

        #[test]
        #[serial_test::serial]
        fn selected_scoop_validates_root_and_target() {
            let _home = crate::test_support::TestHome::new();
            let (root, bin, _) = setup_scoop_shim("codex", "codex", true);
            let _env = crate::test_support::EnvVars::new().set("SCOOP", root.path());
            let mut inst = tool_install(&bin);
            inst.real = Path::new(&bin).canonicalize().unwrap();
            let target = root.path().join("apps/codex/current/codex.exe");
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, "MZ").unwrap();
            let plan = plan_selected_tool_update("codex", &inst).unwrap();
            assert_eq!(plan.source, "scoop");
            assert!(plan.command.ends_with(" update codex"));
            assert_eq!(Path::new(&plan.real_path), target.canonicalize().unwrap());
            assert_ne!(Path::new(&plan.real_path), inst.real);
            let (other, _, _) = setup_scoop_shim("codex", "codex", true);
            {
                let _other_env = crate::test_support::EnvVars::new().set("SCOOP", other.path());
                assert!(plan_selected_tool_update("codex", &inst).is_none());
            }
            let shim = Path::new(&bin).with_extension("shim");
            let original = std::fs::read_to_string(&shim).unwrap();
            let foreign = other.path().join("apps/codex/current/codex.exe");
            std::fs::create_dir_all(foreign.parent().unwrap()).unwrap();
            std::fs::write(&foreign, "MZ").unwrap();
            std::fs::write(&shim, format!("path = {}", foreign.display())).unwrap();
            assert!(plan_selected_tool_update("codex", &inst).is_none());
            std::fs::write(&shim, original).unwrap();
            std::fs::remove_file(target).unwrap();
            assert!(plan_selected_tool_update("codex", &inst).is_none());
            std::fs::write(&shim, "pathology = stale").unwrap();
            assert!(plan_selected_tool_update("codex", &inst).is_none());
        }

        /// #9789：scoop 渠道必须走 `scoop update <app>`。app 名取自 `.shim` 的真身路径
        /// （claude → claude-code、omp → oh-my-pi），不能从命令名猜；有 official_update
        /// 的工具（claude / omp）不得先跑自更新——它们的自更新本质是 npm i -g。
        #[test]
        fn scoop_channel_updates_through_scoop_not_npm() {
            for (tool, app) in [("claude", "claude-code"), ("copilot", "copilot-cli")] {
                let (_dir, bin, scoop) = setup_scoop_shim(app, tool, true);
                let expected = format!("{} update {app}", win_quote_path_for_batch(&scoop));
                assert_eq!(
                    anchored_command_from_paths(tool, &bin, &bin).as_deref(),
                    Some(expected.as_str()),
                    "{tool}"
                );
                assert_eq!(
                    resolve_update_command(tool, &[tool_install(&bin)]),
                    UpdateCommand::Anchored(expected),
                    "{tool}"
                );
            }
        }

        /// codex 没有 official_update：修前会直接落到 sibling npm（#7650 的回潮）。
        #[test]
        fn scoop_channel_updates_codex_through_scoop_not_npm() {
            let (_dir, bin, scoop) = setup_scoop_shim("codex", "codex", true);
            let command = resolve_update_command("codex", &[tool_install(&bin)]);
            let expected = format!("{} update codex", win_quote_path_for_batch(&scoop));
            assert_eq!(command, UpdateCommand::Anchored(expected.clone()));
            assert!(!expected.contains("npm"), "{expected}");
        }

        /// #7650 的护栏不能被削弱：认出是 scoop 但 `scoop.cmd` 不在时，既不回 npm
        /// 也不跑自更新，仍然走 unmanaged 提示（不执行）。
        #[test]
        fn scoop_owned_without_scoop_cli_stays_unmanaged() {
            for tool in ["claude", "codex", "copilot"] {
                let (_dir, bin, _scoop) = setup_scoop_shim("claude-code", "claude", false);
                assert_eq!(
                    resolve_update_command(tool, &[tool_install(&bin)]),
                    UpdateCommand::Unmanaged,
                    "{tool}"
                );
            }
        }

        /// 没有 `.shim` 的原生可执行文件（哪怕整个目录叫 scoop）仍按 #7650 跳过，
        /// 不能因为路径里带 `/scoop/` 就当成 scoop app。
        #[test]
        fn native_install_without_shim_stays_unmanaged() {
            let dir = tempfile::tempdir().unwrap();
            let bin_dir = dir
                .path()
                .join("scoop")
                .join("apps")
                .join("copilot-cli")
                .join("current");
            std::fs::create_dir_all(&bin_dir).unwrap();
            let bin = bin_dir.join("copilot.exe");
            std::fs::write(&bin, [0x4d, 0x5a, 0x90, 0x00]).unwrap();
            assert_eq!(
                resolve_update_command("copilot", &[tool_install(bin.to_string_lossy().as_ref())]),
                UpdateCommand::Unmanaged
            );
        }

        /// scoop 自带 node 里 `npm i -g` 装的 CLI 只有 `.cmd`、没有 `.shim`：渠道判成
        /// scoop 也只说明「node 装在 scoop 里」，升级仍锚定 sibling npm（#9789 的硬约束）。
        #[test]
        fn npm_global_inside_scoop_node_keeps_npm_channel() {
            let (_dir, _sub, bin) =
                setup_sibling("scoop/apps/nodejs24/current/bin", "codex.cmd", &["npm.cmd"]);
            let command = resolve_update_command("codex", &[tool_install(&bin)]);
            assert!(
                matches!(
                    &command,
                    UpdateCommand::Anchored(c)
                        if c.contains("npm") && c.contains("i -g @openai/codex@latest")
                ),
                "{command:?}"
            );
        }


        fn setup_sibling(
            subdir: &str,
            entry: &str,
            siblings: &[&str],
        ) -> (tempfile::TempDir, std::path::PathBuf, String) {
            let dir = tempfile::tempdir().unwrap();
            let sub = if subdir.is_empty() {
                dir.path().to_path_buf()
            } else {
                dir.path().join(subdir)
            };
            std::fs::create_dir_all(&sub).unwrap();
            std::fs::write(sub.join(entry), "").unwrap();
            for s in siblings {
                std::fs::write(sub.join(s), "").unwrap();
            }
            let bin_path = sub.join(entry).to_string_lossy().to_string();
            (dir, sub, bin_path)
        }

        #[test]
        fn win_quote_path_for_batch_handles_metacharacters_and_percent() {
            for (input, expected) in [
                (r"C:\Users\me\npm.cmd", r"C:\Users\me\npm.cmd"),
                (
                    r"C:\Program Files\nodejs\npm.cmd",
                    r#""C:\Program Files\nodejs\npm.cmd""#,
                ),
                (r"C:\Tools&Dev\npm.cmd", r#""C:\Tools&Dev\npm.cmd""#),
                (r"C:\Foo(x86)\npm.cmd", r#""C:\Foo(x86)\npm.cmd""#),
                (r"C:\foo^bar\npm.cmd", r#""C:\foo^bar\npm.cmd""#),
                // `%` 经历 .bat + call 两轮展开须 4 倍转义，且纯 `%` 路径不额外加引号
                (r"C:\path%foo%\npm.cmd", r"C:\path%%%%foo%%%%\npm.cmd"),
                (r"C:\my %dir%\npm.cmd", r#""C:\my %%%%dir%%%%\npm.cmd""#),
            ] {
                assert_eq!(win_quote_path_for_batch(input), expected, "{input}");
            }
        }

        #[test]
        fn sibling_bin_with_ext_respects_extension_priority() {
            let dir = tempfile::tempdir().unwrap();
            let npm_cmd = dir.path().join("npm.cmd");
            let npm_exe = dir.path().join("npm.exe");
            let volta_exe = dir.path().join("volta.exe");
            std::fs::write(&npm_cmd, "").unwrap();
            std::fs::write(&npm_exe, "").unwrap();
            std::fs::write(&volta_exe, "").unwrap();

            let codex = dir.path().join("codex.cmd").to_string_lossy().to_string();
            assert_eq!(
                sibling_bin_with_ext(&codex, "npm", &["cmd", "exe"]).as_deref(),
                Some(npm_cmd.to_string_lossy().as_ref())
            );
            assert_eq!(
                sibling_bin_with_ext(&codex, "volta", &["exe", "cmd"]).as_deref(),
                Some(volta_exe.to_string_lossy().as_ref())
            );
            assert!(sibling_bin_with_ext(&codex, "pnpm", &["cmd", "exe"]).is_none());
            assert!(sibling_bin_with_ext("codex.cmd", "npm", &["cmd"]).is_none());
        }

        #[test]
        fn windows_anchored_upgrade_channels() {
            let (_dir, sub, bin_path) = setup_sibling("Volta", "codex.cmd", &["volta.exe"]);
            let volta = win_quote_path_for_batch(&format!("{}\\volta.exe", sub.to_string_lossy()));
            assert_eq!(
                anchored_command_from_paths("codex", &bin_path, &bin_path).as_deref(),
                Some(format!("{volta} install @openai/codex").as_str())
            );

            // Standalone CLI without sibling manager falls back to self-update only.
            let (_dir, _sub, bin_path) = setup_sibling("", "claude.cmd", &[]);
            assert_eq!(
                anchored_command_from_paths("claude", &bin_path, &bin_path).as_deref(),
                Some(format!("{} update", win_quote_path_for_batch(&bin_path)).as_str())
            );
        }

        #[test]
        fn windows_installer_update_commands_escape_single_quotes() {
            let codex_bin = r"C:\Users\o'brien\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe";
            let codex_real = r"\\?\C:\Users\o'brien\.codex\packages\standalone\releases\0.157.0-x86_64-pc-windows-msvc\bin\codex.exe";
            let codex = anchored_command_from_paths("codex", codex_bin, codex_real).unwrap();
            let expected_codex = powershell_encoded_command(
                "$env:CODEX_NON_INTERACTIVE = '1'; $env:CODEX_INSTALL_DIR = 'C:\\Users\\o''brien\\AppData\\Local\\Programs\\OpenAI\\Codex\\bin'; $env:CODEX_HOME = 'C:\\Users\\o''brien\\.codex'; irm https://chatgpt.com/codex/install.ps1 | iex",
            );
            assert_eq!(
                codex.split_once("-EncodedCommand ").map(|(_, e)| e),
                Some(expected_codex.as_str())
            );
            assert!(!codex.contains("npm"), "{codex}");
        }

        #[test]
        fn windows_full_batch_line_for_percent_path_uses_quadruple_escape() {
            let (_dir, sub, bin_path) = setup_sibling("path%foo%", "codex.cmd", &["npm.cmd"]);
            let anchored = anchored_command_from_paths("codex", &bin_path, &bin_path).unwrap();
            let batch_line = format!("call {anchored}");
            let npm_full = format!("{}\\npm.cmd", sub.to_string_lossy());
            assert_eq!(
                batch_line,
                format!(
                    "call {} i -g @openai/codex@latest",
                    win_quote_path_for_batch(&npm_full)
                )
            );
            assert!(batch_line.contains("%%%%foo%%%%"), "{batch_line}");
            assert!(!batch_line.contains("path%foo%"), "{batch_line}");
        }

        #[test]
        fn wsl_action_line_quotes_unix_installer_without_pipefail() {
            let line = build_wsl_tool_action_line("Ubuntu", CLAUDE_INSTALL_UNIX, None, None)
                .expect("valid WSL command line");
            assert!(line.starts_with("wsl.exe -d Ubuntu --exec sh -c "), "{line}");
            let explicit = build_wsl_tool_action_line("Ubuntu", CLAUDE_INSTALL_UNIX, Some("bash"), None).expect("explicit shell");
            assert!(explicit.starts_with("wsl.exe -d Ubuntu --exec bash -lic "), "{explicit}");
            assert!(!line.contains("| bash") && line.contains(" -o $tmp && bash $tmp"));
        }
    }
}
