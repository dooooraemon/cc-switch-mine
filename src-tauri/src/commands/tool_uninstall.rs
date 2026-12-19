//! Uninstall the detected installation, retaining configuration and user data.
//! Never fall back to a different package manager or delete an arbitrary directory.

use super::*;

/// Every detected installation with its own plan. The user picks one; the others stay.
pub(super) fn candidates(
    tool: &str,
    pref: Option<&WslShellPreferenceInput>,
) -> Result<Vec<ToolUninstallCandidate>, String> {
    #[cfg(target_os = "windows")]
    if let Some(distro) = wsl_distro_for_tool(tool) {
        let plan = wsl_plan(tool, &distro, pref)?;
        let install = ToolInstallation {
            path: plan.path.clone(),
            real: PathBuf::from(&plan.real_path),
            version: None,
            runnable: true,
            error: None,
            exited_with_error: false,
            source: "wsl".into(),
            is_path_default: true,
        };
        return Ok(vec![ToolUninstallCandidate {
            install,
            plan: Some(plan),
            unavailable_reason: None,
            reinstalled_by_updater: false,
        }]);
    }
    let _ = pref;
    let installs = enumerate_tool_installations(tool);
    if installs.is_empty() {
        return Err(format!(
            "Cannot identify the installation of {} to uninstall. Check installations and try again.",
            tool_spec(tool).display_name
        ));
    }
    Ok(installs
        .into_iter()
        .map(|install| {
            let (plan, unavailable_reason) = match plan_for_install(tool, &install) {
                Ok(plan) => (Some(plan), None),
                Err(reason) => (None, Some(reason)),
            };
            ToolUninstallCandidate {
                install,
                plan,
                unavailable_reason,
                reinstalled_by_updater: false,
            }
        })
        .collect())
}

fn plan_for_install(tool: &str, inst: &ToolInstallation) -> Result<ToolUninstallPlan, String> {
    plan_and_removals(tool, inst).map(|(plan, _)| plan)
}

/// The plan plus, for native installs, the exact files it removes (the plan displays them).
fn plan_and_removals(
    tool: &str,
    inst: &ToolInstallation,
) -> Result<(ToolUninstallPlan, Vec<PathBuf>), String> {
    if inst.source == "vscode"
        || crate::vscode_cli::is_vscode_managed_path(Path::new(&inst.path))
        || crate::vscode_cli::is_vscode_managed_path(&inst.real)
    {
        return Err(format!(
            "{} at {} is bundled with VS Code. Uninstall the extension or VS Code from VS Code itself; CC Switch will not modify or delete files inside VS Code.",
            tool_spec(tool).display_name,
            inst.path
        ));
    }
    let mut removals = Vec::new();
    let (command, native) = if let Some(command) = package_uninstall_command(tool, inst)? {
        (command, false)
    } else if known_native_install(tool, inst) {
        removals = native_removal_paths(tool, inst);
        let paths: Vec<String> = removals
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        // Display the equivalent file operation; execution uses remove_file, never a shell.
        #[cfg(target_os = "windows")]
        let command = format!(
            "Remove-Item -LiteralPath {}",
            paths
                .iter()
                .map(|p| format!("'{}'", p.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(", ")
        );
        #[cfg(not(target_os = "windows"))]
        let command = format!(
            "rm -- {}",
            paths.iter().map(|p| quote(p)).collect::<Vec<_>>().join(" ")
        );
        (command, true)
    } else {
        return Err(format!(
            "Cannot automatically uninstall {} at {}. Use the original installer or package manager to uninstall it.",
            tool_spec(tool).display_name, inst.path
        ));
    };
    let plan = ToolUninstallPlan {
        tool: tool.into(),
        path: inst.path.clone(),
        real_path: inst.real.to_string_lossy().into_owned(),
        command,
        native,
        wsl_distro: None,
    };
    Ok((plan, removals))
}

pub(super) fn uninstall(
    tool: &str,
    pref: Option<&WslShellPreferenceInput>,
    confirmed: &ToolUninstallPlan,
    progress: &ToolLifecycleProgress,
) -> Result<(), String> {
    // Never execute a command supplied by the frontend or silently switch installations
    // while the dialog is open / this task is queued behind another lifecycle operation.
    #[cfg(target_os = "windows")]
    if let Some(distro) = wsl_distro_for_tool(tool) {
        // Run the very process the re-derived plan describes (same shell and flag).
        let (current, process) = wsl_plan_and_process(tool, &distro, pref)?;
        validate_confirmed_plan(&current, confirmed)?;
        let output = tool_lifecycle_progress::run_with_progress(process, progress)
            .map_err(|e| format!("Cannot start WSL uninstall: {e}"))?;
        return finish_lifecycle_output(&output);
    }
    let _ = pref;
    // Re-derive the plan for the installation the user picked, not whichever is the default now.
    let installs = enumerate_tool_installations(tool);
    let inst = installs
        .iter()
        .find(|inst| inst.path == confirmed.path)
        .ok_or(
        "Installation changed since the uninstall preview. Check installations and confirm again.",
    )?;
    let (current, removals) = plan_and_removals(tool, inst)?;
    validate_confirmed_plan(&current, confirmed)?;
    if current.native {
        remove_native_files(inst, &removals)?;
    } else {
        run_confirmed_tool_command(&current.command, "tool_uninstall", progress)?;
    }
    // Some managers return zero even if the selected package was not removed.
    verify_removed(tool, &current.path)
}

fn validate_confirmed_plan(
    current: &ToolUninstallPlan,
    confirmed: &ToolUninstallPlan,
) -> Result<(), String> {
    if current != confirmed {
        return Err("Installation changed since the uninstall preview. Check installations and confirm again.".into());
    }
    Ok(())
}

fn verify_removed(tool: &str, path: &str) -> Result<(), String> {
    // exists() follows symlinks and would report a dangling manager shim as removed.
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Cannot verify removal of {path}: {error}")),
        Ok(_) => Err(format!(
            "{} is still installed at {}. Use the original installer or package manager to uninstall it.",
            tool_spec(tool).display_name, path
        )),
    }
}

fn brew_uninstall_command(tool: &str, real: &str) -> Result<Option<String>, String> {
    Ok(verified_brew(tool, real)?
        .map(|(brew, flag, token)| format!("{} uninstall {flag} {}", quote(&brew), quote(token))))
}

pub(super) fn verified_brew<'a>(
    tool: &str,
    real: &'a str,
) -> Result<Option<(String, &'static str, &'a str)>, String> {
    for (marker, flag) in [("/Caskroom/", "--cask"), ("/Cellar/", "--formula")] {
        if let Some((prefix, rest)) = real.split_once(marker) {
            let token = rest.split('/').next().unwrap_or_default();
            let owners: &[(&str, &str)] = match tool {
                "claude" => &[
                    ("/Caskroom/", "claude-code"),
                    ("/Caskroom/", "claude-code@latest"),
                ],
                "codex" => &[("/Caskroom/", "codex")],
                "agy" => &[("/Caskroom/", "antigravity-cli")],
                "copilot" => &[("/Caskroom/", "copilot-cli")],
                _ => &[],
            };
            if !owners.contains(&(marker, token)) {
                return Err(format!("Cannot automatically uninstall {}: Homebrew package {token} is not a verified owner. Use the original installer or package manager.", tool_spec(tool).display_name));
            }
            let brew = format!("{prefix}/bin/brew");
            if !Path::new(&brew).is_file() {
                return Err(format!("Cannot find the Homebrew executable at {brew}. Use the original package manager to uninstall this application."));
            }
            return Ok(Some((brew, flag, token)));
        }
    }
    Ok(None)
}

fn package_uninstall_command(
    tool: &str,
    inst: &ToolInstallation,
) -> Result<Option<String>, String> {
    // Check Homebrew ownership before npm: formulae can contain lib/node_modules.
    if let Some(command) =
        brew_uninstall_command(tool, &inst.real.to_string_lossy().replace('\\', "/"))?
    {
        return Ok(Some(command));
    }
    Ok(node_package_uninstall_command(tool, inst))
}

pub(super) fn quote(value: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        win_quote_path_for_batch(value)
    }
    #[cfg(not(target_os = "windows"))]
    {
        shell_single_quote(value)
    }
}

fn manager_next_to(entry: &str, manager: &str) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        sibling_bin_with_ext(entry, manager, &["cmd", "exe"])
    }
    #[cfg(not(target_os = "windows"))]
    {
        let path = sibling_bin(entry, manager)?;
        Path::new(&path).is_file().then_some(path)
    }
}

/// Read package metadata instead of assuming every script or native binary is npm-owned.
/// The explicit prefix also supports user npm prefixes without a sibling npm executable.
/// Returns the owning package with its prefix: OpenCode 1.x and 2.x are different packages.
fn npm_prefix(tool: &str, inst: &ToolInstallation) -> Option<(&'static str, PathBuf)> {
    npm_prefix_for_layout(tool, inst, cfg!(target_os = "windows"))
}

fn npm_prefix_for_layout(
    tool: &str,
    inst: &ToolInstallation,
    windows: bool,
) -> Option<(&'static str, PathBuf)> {
    let primary = tool_spec(tool).npm_package?;
    npm_prefix_for_package(primary, inst, windows).map(|prefix| (primary, prefix))
}

fn npm_prefix_for_package(
    package: &str,
    inst: &ToolInstallation,
    windows: bool,
) -> Option<PathBuf> {
    let launcher = Path::new(&inst.path);
    let bin = launcher.parent()?;
    // A local node_modules/.bin entry is never a global npm launcher. Pi's
    // managed releases use precisely that layout, even though they contain npm metadata.
    let prefix = if windows {
        if bin.file_name().is_some_and(|name| name == ".bin") {
            return None;
        }
        bin
    } else {
        if bin.file_name()? != "bin" {
            return None;
        }
        bin.parent()?
    };
    let modules = prefix.join(if windows {
        "node_modules"
    } else {
        "lib/node_modules"
    });
    let package_dir = std::fs::canonicalize(modules.join(package)).ok()?;
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(package_dir.join("package.json")).ok()?).ok()?;
    if value.get("name").and_then(|name| name.as_str()) != Some(package) {
        return None;
    }
    let owns_target = inst.real.starts_with(&package_dir);
    // Windows npm shims are files, not symlinks. Their package reference is
    // required as well as the manifest and the global launcher layout.
    let owns_shim = windows
        && !is_native_executable(launcher)
        && std::fs::read_to_string(launcher).is_ok_and(|script| {
            script
                .replace('\\', "/")
                .contains(&format!("node_modules/{package}/"))
        });
    (owns_target || owns_shim).then(|| prefix.to_path_buf())
}

pub(super) fn verified_npm(
    tool: &str,
    inst: &ToolInstallation,
) -> Option<(&'static str, PathBuf, String)> {
    // A source badge or a sibling manager is not proof of package ownership.
    // pnpm/Bun commands remain available manually for the clients that document
    // them; until their global roots are verified, do not guess or fall back to npm.
    // Homebrew/mise can also supply Node itself: after excluding their own
    // formulae and shims, an independently verified npm layout is still valid.
    if !matches!(
        inst.source.as_str(),
        "system" | "nvm" | "fnm" | "homebrew" | "mise"
    ) {
        return None;
    }
    let (package, prefix) = npm_prefix(tool, inst)?;
    let npm = manager_next_to(&inst.path, "npm").or_else(|| {
        resolve_path_default(
            "npm",
            CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
        )
        .ok()
        .flatten()
        .filter(|path| path.is_file())
        .map(|path| {
            // PATH lookup canonicalizes Windows paths; batch `call` rejects verbatim paths.
            #[cfg(target_os = "windows")]
            let path = windows_shell_compatible_path(&path);
            path.to_string_lossy().into_owned()
        })
    })?;
    Some((package, prefix, npm))
}

pub(super) fn npm_command(npm: &str, prefix: &Path, args: &str, package: &str) -> String {
    let command = format!(
        "{} {args} -g --prefix {} {package}",
        quote(npm),
        quote(&prefix.to_string_lossy())
    );
    #[cfg(not(target_os = "windows"))]
    let command = if Path::new(npm).is_absolute() {
        format!("PATH={}:\"$PATH\" {command}", quote(&parent_dir(npm)))
    } else {
        command
    };
    command
}

fn node_package_uninstall_command(tool: &str, inst: &ToolInstallation) -> Option<String> {
    let (package, prefix, npm) = verified_npm(tool, inst)?;
    Some(npm_command(&npm, &prefix, "uninstall", package))
}

pub(super) fn known_native_install(tool: &str, inst: &ToolInstallation) -> bool {
    if inst.source != "system" {
        return false;
    }
    let real = inst.real.to_string_lossy();
    let normalized = real.replace('\\', "/").to_ascii_lowercase();
    if normalized.contains("/node_modules/") || !is_native_executable(&inst.real) {
        return false;
    }
    match tool {
        "claude" => {
            normalized
                .split_once("/.local/share/claude/versions/")
                .is_some_and(|(_, version)| !version.is_empty() && !version.contains('/'))
                || normalized.ends_with("/.local/bin/claude")
                || normalized.ends_with("/.local/bin/claude.exe")
        }
        "codex" => normalized
            .split_once("/packages/standalone/releases/")
            .and_then(|(_, release)| release.split_once('/'))
            .is_some_and(|(version, binary)| {
                !version.is_empty()
                    && matches!(
                        binary,
                        "bin/codex" | "bin/codex.exe" | "codex" | "codex.exe"
                    )
            }),
        // Official install.sh / install.ps1 targets. A cask binary the self-updater
        // replaced in place sits in Homebrew's bin and stays a manual uninstall.
        "agy" => {
            normalized.ends_with("/.local/bin/agy") || normalized.ends_with("/agy/bin/agy.exe")
        }
        _ => false,
    }
}

/// Files removed for a native install: the selected launcher, other launcher symlinks to
/// the same binary in the search directories, and the binary. Launchers first, so a failure never leaves a dangling command.
fn native_removal_paths(tool: &str, inst: &ToolInstallation) -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(&inst.path)];
    for dir in build_tool_search_paths(tool) {
        for launcher in tool_executable_candidates(tool, &dir) {
            let is_symlink = std::fs::symlink_metadata(&launcher)
                .is_ok_and(|metadata| metadata.file_type().is_symlink());
            if is_symlink && std::fs::canonicalize(&launcher).is_ok_and(|real| real == inst.real) {
                paths.push(launcher);
            }
        }
    }
    paths.push(inst.real.clone());
    let mut seen = std::collections::HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
    paths
}

/// Remove only the listed files. No recursive deletion:
/// native installers may keep settings, sessions and projects next to their binaries.
fn remove_native_files(inst: &ToolInstallation, paths: &[PathBuf]) -> Result<(), String> {
    let entry = Path::new(&inst.path);
    // Validate before changing anything. A replaced symlink must not delete a new target.
    if std::fs::canonicalize(entry).map_err(|e| e.to_string())? != inst.real {
        return Err(
            "Installation changed during uninstall. Check installations and try again.".into(),
        );
    }
    for path in paths {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() || metadata.file_type().is_symlink() => {
                std::fs::remove_file(path)
                    .map_err(|e| format!("Cannot remove {}: {e}", path.display()))?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) => return Err(format!("Refusing to remove directory {}", path.display())),
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn wsl_plan(
    tool: &str,
    distro: &str,
    pref: Option<&WslShellPreferenceInput>,
) -> Result<ToolUninstallPlan, String> {
    wsl_plan_and_process(tool, distro, pref).map(|(plan, _)| plan)
}

/// The plan plus the exact process it describes. Without an explicit shell, the probe
/// tries the version check's flags in order and the removal reuses the winning flag.
#[cfg(target_os = "windows")]
fn wsl_plan_and_process(
    tool: &str,
    distro: &str,
    pref: Option<&WslShellPreferenceInput>,
) -> Result<(ToolUninstallPlan, std::process::Command), String> {
    let shell = WslShell::from_pref(pref)?;
    let probe = wsl_probe_script(tool);
    let child = wsl_process(distro, &shell.probe_args(&probe))?
        .spawn()
        .map_err(|e| format!("Cannot inspect WSL installation: {e}"))?;
    let output = wait_child_output(
        child,
        CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
    )?;
    finish_lifecycle_output(&output)?;
    let stdout = decode_command_output(&output.stdout);
    let (path, real_path) = parse_wsl_installation(&stdout)?;
    let auto_flag = match shell {
        WslShell::Explicit { .. } => None,
        WslShell::Auto { .. } => Some(parse_wsl_shell_flag(&stdout)?),
    };
    let script = wsl_uninstall_command(tool, &path, &real_path)?;
    let process = wsl_process(distro, &shell.run_args(&script, auto_flag))?;
    let command = format!(
        "wsl.exe {}",
        process
            .get_args()
            .map(|arg| windows_cmd_double_quote_arg(&arg.to_string_lossy()))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let plan = ToolUninstallPlan {
        tool: tool.into(),
        path,
        real_path,
        command,
        native: false,
        wsl_distro: Some(distro.into()),
    };
    Ok((plan, process))
}

#[cfg(any(target_os = "windows", test))]
fn wsl_probe_script(tool: &str) -> String {
    format!(
        "sh -c {}",
        shell_single_quote(&format!(
            "entry=$(command -v {tool}) && real=$(readlink -f -- \"$entry\") && [ -f \"$real\" ] && printf '__CC_SWITCH_UNINSTALL__\\n%s\\n%s\\n' \"$entry\" \"$real\""
        ))
    )
}

#[cfg(any(target_os = "windows", test))]
const WSL_SHELL_FLAG_MARKER: &str = "__CC_SWITCH_SHELL_FLAG__ ";

/// Auto mode probe, run by an outer `sh -c`: `$1` is the probe, the remaining
/// arguments are flags. Like the version check, try each flag in `$SHELL` until
/// one succeeds (stderr kept only for the last), then report which flag won.
#[cfg(any(target_os = "windows", test))]
const WSL_SHELL_PROBE_LAUNCHER: &str = r#"s=${SHELL:-sh}; script=$1; shift; while [ $# -gt 1 ]; do out=$("$s" "$1" "$script" 2>/dev/null) && { printf '__CC_SWITCH_SHELL_FLAG__ %s\n%s\n' "$1" "$out"; exit 0; }; shift; done; out=$("$s" "$1" "$script") && printf '__CC_SWITCH_SHELL_FLAG__ %s\n%s\n' "$1" "$out""#;

/// Auto mode removal: run `$1` in `$SHELL` with exactly the probe's flag `$2`.
/// Never retry with another flag; a different environment could reach another copy.
#[cfg(any(target_os = "windows", test))]
const WSL_SHELL_RUN_LAUNCHER: &str = r#"s=${SHELL:-sh}; exec "$s" "$2" "$1""#;

#[cfg(any(target_os = "windows", test))]
fn parse_wsl_shell_flag(stdout: &str) -> Result<&'static str, String> {
    let flag = stdout
        .rsplit_once(WSL_SHELL_FLAG_MARKER)
        .and_then(|(_, rest)| rest.lines().next())
        .map(str::trim);
    WSL_AUTO_SHELL_FLAGS
        .into_iter()
        .find(|known| Some(*known) == flag)
        .ok_or_else(|| {
            "Cannot identify the WSL shell. Use the original installer to uninstall it.".into()
        })
}

/// The shell WSL commands run in: the user's preference, or the version check's
/// auto mode (`$SHELL` with `WSL_AUTO_SHELL_FLAGS`, or one preferred flag).
#[cfg(target_os = "windows")]
enum WslShell<'a> {
    Explicit { shell: &'a str, flag: &'a str },
    Auto { flag: Option<&'a str> },
}

#[cfg(target_os = "windows")]
impl<'a> WslShell<'a> {
    fn from_pref(pref: Option<&'a WslShellPreferenceInput>) -> Result<Self, String> {
        let flag = pref.and_then(|p| p.wsl_shell_flag.as_deref());
        let shell = match pref.and_then(|p| p.wsl_shell.as_deref()) {
            Some(shell) => {
                let shell = shell.rsplit('/').next().unwrap_or(shell);
                if !is_valid_shell(shell) {
                    return Err(format!("Invalid WSL shell: {shell}"));
                }
                WslShell::Explicit {
                    shell,
                    flag: flag.unwrap_or_else(|| default_flag_for_shell(shell)),
                }
            }
            None => WslShell::Auto { flag },
        };
        if let WslShell::Explicit { flag, .. } | WslShell::Auto { flag: Some(flag) } = &shell {
            if !is_valid_shell_flag(flag) {
                return Err(format!("Invalid WSL shell flag: {flag}"));
            }
        }
        Ok(shell)
    }

    fn probe_args<'s>(&'s self, script: &'s str) -> Vec<&'s str> {
        match self {
            WslShell::Explicit { shell, flag } => vec![*shell, *flag, script],
            WslShell::Auto { flag } => {
                let mut args = vec!["sh", "-c", WSL_SHELL_PROBE_LAUNCHER, "cc-switch", script];
                match flag {
                    Some(flag) => args.push(*flag),
                    None => args.extend(WSL_AUTO_SHELL_FLAGS),
                }
                args
            }
        }
    }

    fn run_args<'s>(&'s self, script: &'s str, auto_flag: Option<&'static str>) -> Vec<&'s str> {
        match self {
            WslShell::Explicit { shell, flag } => vec![*shell, *flag, script],
            WslShell::Auto { .. } => vec![
                "sh",
                "-c",
                WSL_SHELL_RUN_LAUNCHER,
                "cc-switch",
                script,
                auto_flag.unwrap_or("-c"),
            ],
        }
    }
}

#[cfg(target_os = "windows")]
fn wsl_process(distro: &str, shell_args: &[&str]) -> Result<std::process::Command, String> {
    if !is_valid_wsl_distro_name(distro) {
        return Err(format!("Invalid WSL distro name: {distro}"));
    }
    // Pass an argv directly and use --exec: cmd.exe / WSL's implicit shell must
    // not expand $entry or command substitutions before the chosen shell runs.
    let mut process = std::process::Command::new("wsl.exe");
    process
        .args(["-d", distro, "--exec"])
        .args(shell_args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    Ok(process)
}

#[cfg(any(target_os = "windows", test))]
fn parse_wsl_installation(stdout: &str) -> Result<(String, String), String> {
    let mut lines = stdout
        .rsplit_once("__CC_SWITCH_UNINSTALL__\n")
        .map(|(_, paths)| paths.lines())
        .ok_or(
            "Cannot identify the WSL installation. Use the original installer to uninstall it.",
        )?;
    let path = lines.next().unwrap_or_default();
    let real = lines.next().unwrap_or_default();
    if !path.starts_with('/') || !real.starts_with('/') || lines.next().is_some() {
        return Err("Cannot identify the WSL installation paths. Use the original installer to uninstall it.".into());
    }
    Ok((path.into(), real.into()))
}

#[cfg(any(target_os = "windows", test))]
fn wsl_uninstall_command(tool: &str, path: &str, real: &str) -> Result<String, String> {
    if real.contains("/Cellar/") || real.contains("/Caskroom/") {
        return Err("Use Homebrew to uninstall this WSL application.".into());
    }
    let package = tool_spec(tool)
        .npm_package
        .ok_or("Use the original installer to uninstall this WSL application.")?;
    let prefix = real
        .split_once(&format!("/lib/node_modules/{package}/"))
        .filter(|(prefix, _)| !prefix.is_empty() && path == format!("{prefix}/bin/{tool}"))
        .map(|(prefix, _)| prefix)
        .ok_or(
            "Use the original installer or package manager to uninstall this WSL application.",
        )?;
    let removal = format!(
        "npm uninstall -g --prefix {} {package}",
        shell_single_quote(prefix)
    );
    // The outer shell may be fish. All POSIX syntax stays inside an explicit sh.
    // Recheck the target just before running; do not accept a dangling shim as success.
    let script = format!(
        "entry={} && [ \"$(command -v {tool})\" = \"$entry\" ] && [ \"$(readlink -f -- \"$entry\")\" = {} ] && {removal} && {{ {{ [ ! -e \"$entry\" ] && [ ! -L \"$entry\" ]; }} || {{ echo 'Application is still installed' >&2; exit 1; }}; }}",
        shell_single_quote(path), shell_single_quote(real)
    );
    Ok(format!("sh -c {}", shell_single_quote(&script)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installation(path: &Path) -> ToolInstallation {
        ToolInstallation {
            path: path.to_string_lossy().into_owned(),
            real: std::fs::canonicalize(path).unwrap(),
            version: None,
            runnable: false,
            error: None,
            exited_with_error: false,
            source: "system".into(),
            is_path_default: true,
        }
    }

    fn write_fixture_npm(entry: &Path) -> PathBuf {
        let npm = entry
            .parent()
            .unwrap()
            .join(if cfg!(target_os = "windows") {
                "npm.cmd"
            } else {
                "npm"
            });
        std::fs::write(&npm, "fixture manager").unwrap();
        npm
    }

    #[test]
    #[serial_test::serial]
    fn selected_update_only_calls_the_confirmed_npm_and_rechecks_ownership() {
        let home = crate::test_support::TestHome::new();
        let fixture = |name: &str, default| {
            let root = home.path().join(name);
            let (entry, package) = if cfg!(windows) {
                (
                    root.join("codex.cmd"),
                    root.join("node_modules/@openai/codex"),
                )
            } else {
                (
                    root.join("bin/codex"),
                    root.join("lib/node_modules/@openai/codex"),
                )
            };
            std::fs::create_dir_all(&package).unwrap();
            std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
            std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
            #[cfg(windows)]
            std::fs::write(
                &entry,
                r#"node "%~dp0\node_modules\@openai\codex\codex.js""#,
            )
            .unwrap();
            #[cfg(unix)]
            {
                std::fs::write(package.join("codex.js"), "").unwrap();
                std::os::unix::fs::symlink(package.join("codex.js"), &entry).unwrap();
            }
            let npm = write_fixture_npm(&entry);
            #[cfg(windows)]
            std::fs::write(&npm, "@echo %* > \"%~dp0args.txt\"\r\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::write(&npm, "#!/bin/sh\necho \"$@\" > \"${0%/*}/args.txt\"\n").unwrap();
                std::fs::set_permissions(&npm, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            ToolInstallation {
                is_path_default: default,
                runnable: true,
                version: Some("1.0.0".into()),
                ..installation(&entry)
            }
        };
        let mut installs = [fixture("first", true), fixture("second copy", false)];
        let plan = plan_selected_tool_update("codex", &installs[1]).unwrap();
        let current = matching_tool_update_plan("codex", &installs, &plan).unwrap();
        let marker = |inst: &ToolInstallation| Path::new(&inst.path).with_file_name("args.txt");
        let manager =
            Path::new(&plan.path).with_file_name(if cfg!(windows) { "npm.cmd" } else { "npm" });
        assert!(current.command.contains(&quote(&manager.to_string_lossy())));
        run_confirmed_tool_command(
            &current.command,
            "tool_update",
            &ToolLifecycleProgress::noop(),
        )
        .unwrap();
        assert!(!marker(&installs[0]).exists());
        let args = std::fs::read_to_string(marker(&installs[1])).unwrap();
        assert_eq!(
            args.trim().replace('"', ""),
            format!(
                "i -g --prefix {} @openai/codex@latest",
                home.path().join("second copy").display()
            )
        );
        assert!(matching_tool_update_plan("codex", &installs[..1], &plan).is_err());
        for mutate in [
            |p: &mut ToolUpdatePlan| p.command.push_str(" --force"),
            |p: &mut ToolUpdatePlan| p.real_path.push_str("-other"),
            |p: &mut ToolUpdatePlan| p.version = None,
            |p: &mut ToolUpdatePlan| p.tool = "claude".into(),
        ] {
            let mut changed = plan.clone();
            mutate(&mut changed);
            assert!(matching_tool_update_plan("codex", &installs, &changed).is_err());
        }
        for source in ["vscode", "desktop", "wsl", "unknown"] {
            installs[1].source = source.into();
            assert!(matching_tool_update_plan("codex", &installs, &plan).is_err());
        }
        installs[1].source = "system".into();
        installs[1].version = Some("1.1.0-beta.1".into());
        assert!(plan_selected_tool_update("codex", &installs[1]).is_none());
    }

    #[test]
    fn npm_uninstall_uses_verified_package_and_exact_prefix() {
        let temp = tempfile::tempdir().unwrap();
        let prefix = temp.path().join("custom npm prefix");
        #[cfg(target_os = "windows")]
        let modules = prefix.join("node_modules");
        #[cfg(not(target_os = "windows"))]
        let modules = prefix.join("lib/node_modules");
        let package = modules.join("@openai/codex");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
        let executable = package.join("codex.js");
        std::fs::write(&executable, "launcher").unwrap();
        #[cfg(target_os = "windows")]
        let entry = prefix.join("codex.cmd");
        #[cfg(not(target_os = "windows"))]
        let entry = prefix.join("bin/codex");
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(
            &entry,
            r#"node "%dp0%\node_modules\@openai\codex\codex.js""#,
        )
        .unwrap();
        let inst = ToolInstallation {
            real: if cfg!(target_os = "windows") {
                std::fs::canonicalize(&entry).unwrap()
            } else {
                std::fs::canonicalize(&executable).unwrap()
            },
            ..installation(&entry)
        };
        write_fixture_npm(&entry);
        let command = package_uninstall_command("codex", &inst).unwrap().unwrap();
        assert!(command.contains("uninstall -g --prefix"));
        assert!(command.contains(&quote(&prefix.to_string_lossy())));
        assert!(command.ends_with("@openai/codex"));
        for source in ["homebrew", "mise", "nvm", "fnm"] {
            let managed_node = ToolInstallation {
                source: source.into(),
                real: inst.real.clone(),
                ..installation(&entry)
            };
            assert_eq!(
                package_uninstall_command("codex", &managed_node)
                    .unwrap()
                    .unwrap(),
                command
            );
        }
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"another-package"}"#,
        )
        .unwrap();
        assert!(package_uninstall_command("codex", &inst).unwrap().is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_npm_path_fallback_uses_batch_compatible_path() {
        use std::os::windows::process::CommandExt;
        use std::time::Duration;

        const TEST_PROBE_TIMEOUT: Duration = Duration::from_secs(30);
        const FIXTURE_ROOT: &str = "CC_SWITCH_TEST_NPM_UNINSTALL_ROOT";
        if let Some(root) = std::env::var_os(FIXTURE_ROOT) {
            let root = PathBuf::from(root);
            let prefix = root.join("custom npm prefix");
            let entry = prefix.join("codex.cmd");
            let npm = root.join("Program Files").join("nodejs").join("npm.cmd");
            let marker = npm.with_file_name("npm-args.txt");
            let inst = installation(&entry);
            assert!(manager_next_to(&inst.path, "npm").is_none());

            let resolved = resolve_path_default(
                "npm",
                CommandDeadline::from_timeout(Some(TEST_PROBE_TIMEOUT)),
            )
            .unwrap()
            .expect("npm should resolve from the separate PATH directory");
            assert_eq!(resolved, std::fs::canonicalize(&npm).unwrap());
            assert!(resolved.to_string_lossy().starts_with(r"\\?\"));

            let plan = plan_for_install("codex", &inst).unwrap();
            let arguments = format!(
                "uninstall -g --prefix {} @openai/codex",
                quote(&prefix.to_string_lossy())
            );
            let npm_for_batch = windows_shell_compatible_path(&resolved);
            assert_eq!(
                plan.command,
                format!("{} {arguments}", quote(&npm_for_batch.to_string_lossy()))
            );
            assert!(!plan.native);
            assert!(!plan.command.contains(r"\\?\"));
            assert!(!marker.exists(), "planning must not execute npm");

            run_confirmed_tool_command(
                &plan.command,
                "tool_uninstall",
                &ToolLifecycleProgress::noop(),
            )
            .expect("PATH npm.cmd should execute via batch call");
            assert_eq!(std::fs::read_to_string(marker).unwrap().trim(), arguments);
            return;
        }

        let temp = tempfile::tempdir().unwrap();
        let prefix = temp.path().join("custom npm prefix");
        let package = prefix.join("node_modules/@openai/codex");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
        std::fs::write(
            prefix.join("codex.cmd"),
            "@echo off\r\nrem node_modules/@openai/codex/codex.js\r\n",
        )
        .unwrap();
        let node_dir = temp.path().join("Program Files").join("nodejs");
        std::fs::create_dir_all(&node_dir).unwrap();
        std::fs::write(
            node_dir.join("npm.cmd"),
            "@echo off\r\n>\"%~dp0npm-args.txt\" echo %*\r\nexit /b 0\r\n",
        )
        .unwrap();

        let inherited_path = std::env::var_os("PATH").unwrap_or_default();
        let path = std::env::join_paths(
            std::iter::once(node_dir.clone()).chain(std::env::split_paths(&inherited_path)),
        )
        .unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "commands::misc::tool_uninstall::tests::windows_npm_path_fallback_uses_batch_compatible_path",
                "--nocapture",
            ])
            .env(FIXTURE_ROOT, temp.path())
            .env("PATH", path)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "PATH fallback regression failed:\n{}\n{}",
            decode_command_output(&output.stdout),
            decode_command_output(&output.stderr)
        );
        assert!(node_dir.join("npm-args.txt").is_file());
    }

    #[test]
    fn npm_layout_ownership_rejects_unrelated_and_local_installs() {
        // 1. Windows `.cmd` must reference the package; unrelated launcher is rejected.
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("node_modules/@openai/codex");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
        let executable = temp.path().join("codex.cmd");
        std::fs::write(&executable, "unrelated launcher").unwrap();
        assert!(npm_prefix("codex", &installation(&executable)).is_none());
        std::fs::write(
            &executable,
            r#"node "%dp0%\node_modules\@openai\codex\bin\codex.js""#,
        )
        .unwrap();
        assert_eq!(
            npm_prefix_for_layout("codex", &installation(&executable), true),
            Some(("@openai/codex", temp.path().to_path_buf()))
        );

        // 2. Local `node_modules/.bin` and installer launchers are rejected on both layouts.
        for windows in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let release = temp.path().join(".claude/install/releases/1.0");
            let pkg = release.join("node_modules/@openai/codex");
            std::fs::create_dir_all(&pkg).unwrap();
            std::fs::write(pkg.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
            let target = pkg.join("cli.js");
            std::fs::write(&target, "launcher").unwrap();
            let local_bin = release.join("node_modules/.bin/codex");
            std::fs::create_dir_all(local_bin.parent().unwrap()).unwrap();
            std::fs::write(&local_bin, "launcher").unwrap();
            let inst = ToolInstallation {
                real: std::fs::canonicalize(&target).unwrap(),
                ..installation(&local_bin)
            };
            assert!(npm_prefix_for_layout("codex", &inst, windows).is_none());
            assert!(npm_prefix_for_layout("codex", &installation(&target), windows).is_none());
            let bin = temp.path().join(".local/bin/codex");
            std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
            std::fs::write(&bin, "#!/bin/sh\nexec release/node_modules/.bin/codex").unwrap();
            assert!(npm_prefix_for_layout("codex", &installation(&bin), windows).is_none());
        }

        // 3. POSIX global npm requires `lib/node_modules` AND a matching `<prefix>/bin/<tool>`.
        let temp = tempfile::tempdir().unwrap();
        let prefix = temp.path().join("custom prefix");
        let pkg = prefix.join("lib/node_modules/@openai/codex");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(pkg.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
        let target = pkg.join("codex.js");
        std::fs::write(&target, "launcher").unwrap();
        let inst = ToolInstallation {
            path: prefix.join("bin/codex").to_string_lossy().into_owned(),
            ..installation(&target)
        };
        assert_eq!(
            npm_prefix_for_layout("codex", &inst, false),
            Some(("@openai/codex", prefix))
        );
        let unrelated = ToolInstallation {
            path: temp.path().join("bin/codex").to_string_lossy().into_owned(),
            ..inst
        };
        assert!(npm_prefix_for_layout("codex", &unrelated, false).is_none());
    }

    #[test]
    fn unverified_sources_and_receipts_do_not_prove_ownership() {
        for (tool, manager) in [("codex", "volta"), ("claude", "pnpm"), ("copilot", "bun")] {
            let temp = tempfile::tempdir().unwrap();
            let entry = temp.path().join(format!("{tool}.cmd"));
            std::fs::write(&entry, "unrelated launcher").unwrap();
            for suffix in ["", ".cmd", ".exe"] {
                std::fs::write(temp.path().join(format!("{manager}{suffix}")), "manager").unwrap();
            }
            let inst = ToolInstallation {
                source: manager.into(),
                ..installation(&entry)
            };
            assert!(plan_for_install(tool, &inst).is_err());
            assert!(entry.exists());
        }
    }

    #[test]
    fn native_layout_ownership_requires_matching_installer_binary() {
        let temp = tempfile::tempdir().unwrap();

        // Unknown binary is neither npm nor native.
        let unknown = temp.path().join("codex.exe");
        std::fs::write(&unknown, "MZ").unwrap();
        assert!(package_uninstall_command("codex", &installation(&unknown))
            .unwrap()
            .is_none());
        assert!(!known_native_install("codex", &installation(&unknown)));

        // Launcher in installer dir pointing to an unrelated binary is rejected.
        let inst = ToolInstallation {
            path: temp
                .path()
                .join("Programs/OpenAI/Codex/bin/codex.exe")
                .to_string_lossy()
                .into_owned(),
            ..installation(&unknown)
        };
        assert!(!known_native_install("codex", &inst));

        // User shell wrapper in `~/.local/bin` is rejected; ELF/Mach-O native binary is accepted.
        let local_bin = temp.path().join(".local/bin");
        std::fs::create_dir_all(&local_bin).unwrap();
        let claude = local_bin.join("claude");
        std::fs::write(&claude, "#!/bin/sh\necho my wrapper\n").unwrap();
        assert!(plan_for_install("claude", &installation(&claude)).is_err());
        std::fs::write(&claude, b"\x7fELF").unwrap();
        assert!(
            plan_for_install("claude", &installation(&claude))
                .unwrap()
                .native
        );

        for (tool, binary) in [
            (
                "codex",
                ".codex/packages/standalone/releases/0.157.0-linux/bin/codex",
            ),
            ("agy", ".local/bin/agy"),
            ("agy", "AppData/Local/agy/bin/agy.exe"),
        ] {
            let path = temp.path().join(binary);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"\x7fELF").unwrap();
            assert!(known_native_install(tool, &installation(&path)), "{binary}");
        }
    }

    #[test]
    fn wsl_uninstall_checks_the_selected_linux_prefix() {
        let command = wsl_uninstall_command(
            "codex",
            "/usr/local/bin/codex",
            "/usr/local/lib/node_modules/@openai/codex/bin/codex.js",
        )
        .unwrap();
        assert!(command.starts_with("sh -c '"));
        assert!(command.contains("command -v codex"));
        assert!(command.contains("/lib/node_modules/@openai/codex/"));
        assert!(command.contains("npm uninstall -g --prefix"));
        assert!(!command.contains("call "));
        assert!(command.contains("[ ! -L"));
        for (path, real) in [
            ("/usr/local/bin/codex", "/usr/local/Cellar/mise/1/bin/mise"),
            (
                "/home/me/project/node_modules/.bin/codex",
                "/home/me/project/node_modules/@openai/codex/bin/codex.js",
            ),
            (
                "/home/me/.local/bin/codex",
                "/home/me/release/lib/node_modules/@openai/codex/bin/codex.js",
            ),
        ] {
            assert!(wsl_uninstall_command("codex", path, real).is_err());
        }
    }

    #[test]
    fn wsl_probe_and_shell_flag_parsing() {
        let p = "echo s; codex --version";
        assert_eq!(
            wsl_auto_shell_command(p, None),
            format!("\"${{SHELL:-sh}}\" -lic '{p}' 2>/dev/null || \"${{SHELL:-sh}}\" -lc '{p}' 2>/dev/null || \"${{SHELL:-sh}}\" -c '{p}'")
        );
        assert_eq!(
            wsl_auto_shell_command(p, Some("-lc")),
            format!("\"${{SHELL:-sh}}\" -lc '{p}'")
        );

        assert_eq!(
            parse_wsl_shell_flag(
                "noise\n__CC_SWITCH_SHELL_FLAG__ -lc\n__CC_SWITCH_UNINSTALL__\n/a\n/b\n"
            ),
            Ok("-lc")
        );
        assert!(parse_wsl_shell_flag("__CC_SWITCH_UNINSTALL__\n/a\n/b\n").is_err());
        assert!(parse_wsl_shell_flag("__CC_SWITCH_SHELL_FLAG__ -x\n").is_err());

        assert_eq!(
            parse_wsl_installation(
                "login output\n__CC_SWITCH_UNINSTALL__\n/usr/bin/codex\n/opt/codex\n"
            )
            .unwrap(),
            ("/usr/bin/codex".into(), "/opt/codex".into())
        );
        assert!(parse_wsl_installation("__CC_SWITCH_UNINSTALL__\ncodex\n/opt/codex\n").is_err());
        assert!(parse_wsl_installation(
            "__CC_SWITCH_UNINSTALL__\n/usr/bin/codex\n/opt/codex\nextra\n"
        )
        .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn wsl_auto_probe_and_removal_match_the_version_check_shell() {
        use std::{fs, os::unix::fs::PermissionsExt};
        for shell in ["/bin/bash", "/bin/dash"] {
            if !Path::new(shell).exists() {
                continue;
            }
            let home = tempfile::tempdir().unwrap();
            let rc_bin = home.path().join("interactive");
            let base_bin = home.path().join("base");
            for dir in [&rc_bin, &base_bin] {
                fs::create_dir_all(dir).unwrap();
                let tool = dir.join("codex");
                fs::write(&tool, "#!/bin/sh\necho 1.0.0\n").unwrap();
                fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
            }
            let export = format!("export PATH='{}':\"$PATH\"\n", rc_bin.display());
            fs::write(
                home.path().join(".bashrc"),
                format!("case $- in *i*) ;; *) return ;; esac\n{export}"),
            )
            .unwrap();
            fs::write(home.path().join(".profile"), ". \"$HOME/.bashrc\"\n").unwrap();
            fs::write(home.path().join(".shrc"), &export).unwrap();
            let run = |args: &[&str]| {
                let mut command = std::process::Command::new("sh");
                command
                    .args(args)
                    .env_clear()
                    .env("HOME", home.path())
                    .env("SHELL", shell)
                    .env("PATH", format!("{}:/usr/bin:/bin", base_bin.display()))
                    .stdin(std::process::Stdio::null());
                if shell.ends_with("dash") {
                    command.env("ENV", home.path().join(".shrc"));
                }
                let output = command.output().unwrap();
                assert!(output.status.success(), "{shell}: {output:?}");
                String::from_utf8_lossy(&output.stdout).into_owned()
            };
            let last = |out: String| out.lines().last().unwrap_or_default().to_string();
            let rc_tool = rc_bin.join("codex").display().to_string();
            let base_tool = base_bin.join("codex").display().to_string();

            let detected = last(run(&[
                "-c",
                &wsl_auto_shell_command("command -v codex", None),
            ]));
            assert_eq!(detected, rc_tool, "{shell}: version check");
            assert_eq!(last(run(&["-c", "command -v codex"])), base_tool);

            let probe = wsl_probe_script("codex");
            let mut args = vec!["-c", WSL_SHELL_PROBE_LAUNCHER, "cc-switch", &probe];
            args.extend(WSL_AUTO_SHELL_FLAGS);
            let stdout = run(&args);
            let (path, _) = parse_wsl_installation(&stdout).unwrap();
            assert_eq!(path, detected, "{shell}: uninstall probe");
            let flag = parse_wsl_shell_flag(&stdout).unwrap();
            assert_eq!(flag, "-lic", "{shell}");
            let removal = run(&[
                "-c",
                WSL_SHELL_RUN_LAUNCHER,
                "cc-switch",
                "command -v codex",
                flag,
            ]);
            assert_eq!(last(removal), detected, "{shell}: removal");
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn wsl_uninstall_passes_the_script_verbatim_to_the_selected_shell() {
        let script = wsl_uninstall_command(
            "codex",
            "/home/me/npm prefix's/bin/codex",
            "/home/me/npm prefix's/lib/node_modules/@openai/codex/bin/codex.js",
        )
        .unwrap();
        let fish = WslShellPreferenceInput {
            wsl_shell: Some("/usr/bin/fish".into()),
            wsl_shell_flag: Some("-lc".into()),
        };
        let explicit = WslShell::from_pref(Some(&fish)).unwrap();
        assert_eq!(explicit.probe_args(&script), ["fish", "-lc", &script]);
        let process = wsl_process("Ubuntu", &explicit.run_args(&script, None)).unwrap();
        let args: Vec<_> = process
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, ["-d", "Ubuntu", "--exec", "fish", "-lc", &script]);
        assert!(wsl_process("invalid distro", &[&script]).is_err());

        let launcher = |s: &'static str| ["sh", "-c", s, "cc-switch", script.as_str()];
        let auto = WslShell::from_pref(None).unwrap();
        let mut probe = launcher(WSL_SHELL_PROBE_LAUNCHER).to_vec();
        probe.extend(WSL_AUTO_SHELL_FLAGS);
        assert_eq!(auto.probe_args(&script), probe);
        let mut run = launcher(WSL_SHELL_RUN_LAUNCHER).to_vec();
        run.push("-lic");
        assert_eq!(auto.run_args(&script, Some("-lic")), run);

        for invalid in [
            WslShellPreferenceInput {
                wsl_shell: Some("other".into()),
                wsl_shell_flag: None,
            },
            WslShellPreferenceInput {
                wsl_shell: None,
                wsl_shell_flag: Some("-x".into()),
            },
        ] {
            assert!(WslShell::from_pref(Some(&invalid)).is_err());
        }
    }

    #[test]
    fn brew_uninstall_allows_only_verified_formula_or_cask() {
        for (tool, real) in [
            ("codex", "/opt/homebrew/Cellar/mise/1/bin/mise"),
            ("claude", "/opt/homebrew/Cellar/volta/1/bin/volta-shim"),
            ("claude", "/opt/homebrew/Cellar/claude-code/1/bin/claude"),
            ("codex", "/opt/homebrew/Cellar/codex/1/bin/codex"),
            ("codex", "/opt/homebrew/Caskroom/unrelated/1/bin/codex"),
        ] {
            let inst = ToolInstallation {
                path: format!("/Users/me/.local/share/mise/shims/{tool}"),
                real: real.into(),
                version: None,
                runnable: false,
                error: None,
                exited_with_error: false,
                source: "homebrew".into(),
                is_path_default: true,
            };
            assert!(plan_for_install(tool, &inst).is_err(), "{tool}: {real}");
        }

        let temp = tempfile::tempdir().unwrap();
        let prefix = temp.path().to_string_lossy().replace('\\', "/");
        let brew = format!("{prefix}/bin/brew");
        std::fs::create_dir_all(temp.path().join("bin")).unwrap();
        std::fs::write(&brew, "fixture brew").unwrap();

        for (tool, location, token, flag) in [
            ("claude", "Caskroom", "claude-code", "--cask"),
            ("claude", "Caskroom", "claude-code@latest", "--cask"),
            ("codex", "Caskroom", "codex", "--cask"),
            ("agy", "Caskroom", "antigravity-cli", "--cask"),
            ("copilot", "Caskroom", "copilot-cli", "--cask"),
        ] {
            let real = format!("{prefix}/{location}/{token}/1/bin/{tool}");
            let command = brew_uninstall_command(tool, &real).unwrap().unwrap();
            assert_eq!(
                command,
                format!("{} uninstall {flag} {}", quote(&brew), quote(token))
            );
        }
        let inst = ToolInstallation {
            path: format!("{prefix}/bin/codex"),
            real: format!("{prefix}/Caskroom/codex/1/bin/codex").into(),
            version: None,
            runnable: true,
            error: None,
            exited_with_error: false,
            source: "homebrew".into(),
            is_path_default: true,
        };
        let plan = plan_for_install("codex", &inst).unwrap();
        assert!(plan.command.contains("uninstall --cask") && !plan.command.contains("npm"));
        std::fs::remove_file(&brew).unwrap();
        assert!(plan_for_install("codex", &inst).is_err());
    }

    #[test]
    fn confirmation_and_native_removal_reject_changed_targets_and_keep_config() {
        let temp = tempfile::tempdir().unwrap();
        let bin_dir = temp.path().join(".local").join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let entry = bin_dir.join("agy");
        std::fs::write(&entry, b"\x7fELF").unwrap();
        let plan = plan_for_install("agy", &installation(&entry)).unwrap();
        assert!(validate_confirmed_plan(&plan, &plan).is_ok());

        for mutate in [
            |p: &mut ToolUninstallPlan| p.path.push_str("-other"),
            |p: &mut ToolUninstallPlan| p.real_path.push_str("-other"),
            |p: &mut ToolUninstallPlan| p.command.push_str(" --full"),
            |p: &mut ToolUninstallPlan| p.wsl_distro = Some("Ubuntu".into()),
        ] {
            let mut changed = plan.clone();
            mutate(&mut changed);
            assert!(validate_confirmed_plan(&changed, &plan).is_err());
        }

        // Native removal rejects mismatched real target and preserves sibling config files.
        let executable = temp.path().join("claude.exe");
        let config = temp.path().join("settings.json");
        std::fs::write(&executable, "MZ").unwrap();
        std::fs::write(&config, "settings").unwrap();
        let mut wrong = installation(&executable);
        wrong.real = temp.path().join("another.exe");
        assert!(remove_native_files(&wrong, std::slice::from_ref(&executable)).is_err());
        assert!(executable.exists());

        let inst = installation(&executable);
        remove_native_files(&inst, std::slice::from_ref(&inst.real)).unwrap();
        assert!(!executable.exists());
        assert_eq!(std::fs::read_to_string(config).unwrap(), "settings");
    }

    #[cfg(unix)]
    #[test]
    fn removal_verification_rejects_dangling_symlinks() {
        let temp = tempfile::tempdir().unwrap();
        let entry = temp.path().join("codex");
        std::os::unix::fs::symlink(temp.path().join("missing-mise"), &entry).unwrap();
        assert!(!entry.exists());
        assert!(verify_removed("codex", &entry.to_string_lossy()).is_err());
        std::fs::remove_file(&entry).unwrap();
        assert!(verify_removed("codex", &entry.to_string_lossy()).is_ok());
    }

    #[test]
    fn vscode_managed_installs_never_produce_uninstall_plan() {
        let temp = tempfile::tempdir().unwrap();
        let claude_ext = temp.path().join(
            ".vscode/extensions/anthropic.claude-code-2.1.346-win32-x64/resources/native-binary/claude.exe",
        );
        let codex_ext = temp
            .path()
            .join(".vscode-insiders/extensions/openai.chatgpt-26.1201.41126-win32-x64/bin/windows-x86_64/codex.exe");
        let copilot_runtime = temp.path().join(
            "Microsoft VS Code/c1c08d4bc3/resources/app/node_modules.asar.unpacked/@microsoft/copilot-sdk-win32-x64/prebuilds/win32-x64/copilot-runtime.exe",
        );
        for path in [&claude_ext, &codex_ext, &copilot_runtime] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "MZ").unwrap();
        }

        for (tool, path) in [
            ("claude", &claude_ext),
            ("codex", &codex_ext),
            ("copilot", &copilot_runtime),
        ] {
            let vscode_inst = ToolInstallation {
                source: "vscode".into(),
                ..installation(path)
            };
            let err = plan_for_install(tool, &vscode_inst).unwrap_err();
            assert!(err.contains("VS Code"), "{tool}: {err}");

            // Even if `source` were misclassified, the VS Code path guard still refuses deletion.
            let spoofed_inst = ToolInstallation {
                source: "system".into(),
                ..installation(path)
            };
            let spoofed_err = plan_for_install(tool, &spoofed_inst).unwrap_err();
            assert!(spoofed_err.contains("VS Code"), "{tool}: {spoofed_err}");
            assert!(path.exists(), "VS Code file must never be modified");
        }
    }
}
