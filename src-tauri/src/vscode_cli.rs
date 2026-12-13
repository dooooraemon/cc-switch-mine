//! Discovery of official VS Code / VS Code Insiders bundled CLIs and runtimes
//! for Claude Code, Codex, and GitHub Copilot.
//!
//! Strictly limited to VS Code Stable and VS Code Insiders; third-party editor
//! forks (Cursor, Windsurf, Trae, VSCodium, Exploration) are never scanned.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const MAX_OBSOLETE_BYTES: u64 = 1024 * 1024;
const MAX_PRODUCT_JSON_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum VsCodeEdition {
    Stable,
    Insiders,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VsCodeCliKind {
    /// 完整可运行的 CLI（支持 `--version`、内部调用与交互终端）
    Cli,
    /// VS Code 内置无头运行时（如 `copilot-runtime.exe`，仅用于「应用」页识别与版本展示，不参与交互终端与内部 CLI 执行）
    HeadlessRuntime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VsCodeCliCandidate {
    pub(crate) path: PathBuf,
    pub(crate) edition: VsCodeEdition,
    pub(crate) kind: VsCodeCliKind,
    /// 仅 `HeadlessRuntime` 预填元数据版本号；普通 `Cli` 为 `None`（交由 `--version` 实测）
    pub(crate) metadata_version: Option<String>,
}

/// 探测指定工具在 VS Code / VS Code Insiders 中的候选安装。
/// 仅覆盖 `claude`、`codex`、`copilot`，其余工具直接返回空。
pub(crate) fn discover_vscode_cli_candidates(tool: &str) -> Vec<VsCodeCliCandidate> {
    if !matches!(tool, "claude" | "codex" | "copilot") {
        return Vec::new();
    }

    let ext_candidates = discover_extension_candidates_in_roots(tool, &extension_roots());
    if tool != "copilot" || !ext_candidates.is_empty() {
        return ext_candidates;
    }

    discover_copilot_runtime_in_install_roots(&vscode_install_roots())
}

/// 返回指定工具首个可独立运行的 VS Code 扩展 CLI（永不返回 `HeadlessRuntime`）。
pub(crate) fn discover_runnable_vscode_cli(tool: &str) -> Option<PathBuf> {
    discover_vscode_cli_candidates(tool)
        .into_iter()
        .find(|candidate| candidate.kind == VsCodeCliKind::Cli)
        .map(|candidate| candidate.path)
}

/// 判断本机是否检测到 VS Code / Insiders 内置的 Copilot 无头运行时。
pub(crate) fn has_vscode_headless_copilot_runtime() -> bool {
    discover_vscode_cli_candidates("copilot")
        .into_iter()
        .any(|candidate| candidate.kind == VsCodeCliKind::HeadlessRuntime)
}

/// 纯路径规则判断该路径是否归属 VS Code / Insiders 扩展目录或内置 `copilot-sdk` 运行时目录。
pub(crate) fn is_vscode_managed_path(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if normalized.contains("/.vscode/extensions/")
        || normalized.contains("/.vscode-insiders/extensions/")
    {
        return true;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_ascii_lowercase);
    normalized.contains("/@microsoft/copilot-sdk-")
        && file_name
            .as_deref()
            .is_some_and(|name| name.starts_with("copilot-runtime"))
}

fn extension_roots() -> Vec<(VsCodeEdition, PathBuf)> {
    let home = crate::config::get_home_dir();
    if home.as_os_str().is_empty() {
        return Vec::new();
    }
    vec![
        (
            VsCodeEdition::Stable,
            home.join(".vscode").join("extensions"),
        ),
        (
            VsCodeEdition::Insiders,
            home.join(".vscode-insiders").join("extensions"),
        ),
    ]
}

fn normalize_obsolete_key(name: &str) -> String {
    #[cfg(windows)]
    {
        name.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        name.to_string()
    }
}

fn load_obsolete_extensions(ext_dir: &Path) -> HashSet<String> {
    let path = ext_dir.join(".obsolete");
    let Ok(metadata) = fs::metadata(&path) else {
        return HashSet::new();
    };
    if !metadata.is_file() || metadata.len() > MAX_OBSOLETE_BYTES {
        return HashSet::new();
    }
    let Ok(bytes) = fs::read(&path) else {
        return HashSet::new();
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(&bytes) else {
        return HashSet::new();
    };
    map.into_iter()
        .filter_map(|(key, value)| {
            (value.as_bool() == Some(true)).then(|| normalize_obsolete_key(&key))
        })
        .collect()
}

struct ExtensionToolSpec {
    prefixes: &'static [&'static str],
    relative_binaries: &'static [&'static str],
    reject_copilot_placeholders: bool,
}

fn join_slash_rel(base: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .filter(|seg| !seg.is_empty())
        .fold(base.to_path_buf(), |acc, seg| acc.join(seg))
}

fn extension_tool_spec(tool: &str) -> Option<ExtensionToolSpec> {
    match tool {
        "claude" => Some(ExtensionToolSpec {
            prefixes: &["anthropic.claude-code-"],
            #[cfg(target_os = "windows")]
            relative_binaries: &["resources/native-binary/claude.exe"],
            #[cfg(not(target_os = "windows"))]
            relative_binaries: &["resources/native-binary/claude"],
            reject_copilot_placeholders: false,
        }),
        "codex" => Some(ExtensionToolSpec {
            prefixes: &["openai.chatgpt-"],
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            relative_binaries: &["bin/windows-x86_64/codex.exe", "bin/codex.exe"],
            #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
            relative_binaries: &["bin/windows-aarch64/codex.exe", "bin/codex.exe"],
            #[cfg(all(
                target_os = "windows",
                not(any(target_arch = "x86_64", target_arch = "aarch64"))
            ))]
            relative_binaries: &["bin/codex.exe"],
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            relative_binaries: &["bin/macos-aarch64/codex", "bin/codex"],
            #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
            relative_binaries: &["bin/macos-x86_64/codex", "bin/codex"],
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            relative_binaries: &["bin/linux-x86_64/codex", "bin/codex"],
            #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
            relative_binaries: &["bin/linux-aarch64/codex", "bin/codex"],
            #[cfg(not(any(
                target_os = "windows",
                all(
                    target_os = "macos",
                    any(target_arch = "aarch64", target_arch = "x86_64")
                ),
                all(
                    target_os = "linux",
                    any(target_arch = "x86_64", target_arch = "aarch64")
                )
            )))]
            relative_binaries: &["bin/codex"],
            reject_copilot_placeholders: false,
        }),
        "copilot" => Some(ExtensionToolSpec {
            // 较长前缀排在前面，避免 `github.copilot-` 截断 `github.copilot-chat-` 留下 `chat-`。
            prefixes: &["github.copilot-chat-", "github.copilot-"],
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            relative_binaries: &[
                "bin/windows-x86_64/copilot.exe",
                "resources/native-binary/copilot.exe",
                "bin/copilot.exe",
            ],
            #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
            relative_binaries: &[
                "bin/windows-aarch64/copilot.exe",
                "resources/native-binary/copilot.exe",
                "bin/copilot.exe",
            ],
            #[cfg(all(
                target_os = "windows",
                not(any(target_arch = "x86_64", target_arch = "aarch64"))
            ))]
            relative_binaries: &["resources/native-binary/copilot.exe", "bin/copilot.exe"],
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            relative_binaries: &[
                "bin/macos-aarch64/copilot",
                "resources/native-binary/copilot",
                "bin/copilot",
            ],
            #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
            relative_binaries: &[
                "bin/macos-x86_64/copilot",
                "resources/native-binary/copilot",
                "bin/copilot",
            ],
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            relative_binaries: &[
                "bin/linux-x86_64/copilot",
                "resources/native-binary/copilot",
                "bin/copilot",
            ],
            #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
            relative_binaries: &[
                "bin/linux-aarch64/copilot",
                "resources/native-binary/copilot",
                "bin/copilot",
            ],
            #[cfg(not(any(
                target_os = "windows",
                all(
                    target_os = "macos",
                    any(target_arch = "aarch64", target_arch = "x86_64")
                ),
                all(
                    target_os = "linux",
                    any(target_arch = "x86_64", target_arch = "aarch64")
                )
            )))]
            relative_binaries: &["resources/native-binary/copilot", "bin/copilot"],
            reject_copilot_placeholders: true,
        }),
        _ => None,
    }
}

fn match_extension_prefix<'a>(dir_name: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|prefix| {
        dir_name
            .get(..prefix.len())
            .filter(|head| head.eq_ignore_ascii_case(prefix))
            .map(|_| &dir_name[prefix.len()..])
    })
}

fn parse_extension_dir_version(dir_name: &str, prefixes: &[&str]) -> Option<Vec<u64>> {
    let rest = match_extension_prefix(dir_name, prefixes)?;
    let core = rest.split(['-', '+']).next().unwrap_or("");
    let nums: Vec<u64> = core
        .split('.')
        .map_while(|seg| seg.parse::<u64>().ok())
        .collect();
    if nums.is_empty() {
        return None;
    }
    Some(nums)
}

fn path_contains_copilot_placeholder_marker(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    normalized.contains("copilot-shim")
        || normalized.contains("copilot-runtime")
        || normalized.contains("copilot-launcher")
}

fn is_copilot_placeholder_binary(path: &Path) -> bool {
    path_contains_copilot_placeholder_marker(path)
        || fs::canonicalize(path).is_ok_and(|real| path_contains_copilot_placeholder_marker(&real))
}

struct RankedExtensionCandidate {
    version: Vec<u64>,
    modified: Option<SystemTime>,
    dir_name: String,
    edition: VsCodeEdition,
    path: PathBuf,
}

fn discover_extension_candidates_in_roots(
    tool: &str,
    roots: &[(VsCodeEdition, PathBuf)],
) -> Vec<VsCodeCliCandidate> {
    let Some(spec) = extension_tool_spec(tool) else {
        return Vec::new();
    };

    let mut per_edition_winners = Vec::new();
    for (edition, ext_dir) in roots {
        let Ok(entries) = fs::read_dir(ext_dir) else {
            continue;
        };
        let obsolete = load_obsolete_extensions(ext_dir);
        let mut ranked = Vec::new();

        for entry in entries.flatten() {
            let dir_path = entry.path();
            if !dir_path.is_dir() {
                continue;
            }
            let Some(dir_name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if obsolete.contains(&normalize_obsolete_key(&dir_name)) {
                continue;
            }
            let Some(version) = parse_extension_dir_version(&dir_name, spec.prefixes) else {
                continue;
            };
            let Some(binary) = spec
                .relative_binaries
                .iter()
                .map(|rel| join_slash_rel(&dir_path, rel))
                .find(|candidate| {
                    candidate.is_file()
                        && (!spec.reject_copilot_placeholders
                            || !is_copilot_placeholder_binary(candidate))
                })
            else {
                continue;
            };
            let modified = fs::metadata(&binary)
                .ok()
                .and_then(|meta| meta.modified().ok());
            ranked.push(RankedExtensionCandidate {
                version,
                modified,
                dir_name,
                edition: *edition,
                path: binary,
            });
        }

        ranked.sort_by(|a, b| {
            b.version
                .cmp(&a.version)
                .then_with(|| b.modified.cmp(&a.modified))
                .then_with(|| b.dir_name.cmp(&a.dir_name))
        });

        if let Some(best) = ranked.into_iter().next() {
            per_edition_winners.push(best);
        }
    }

    per_edition_winners.sort_by(|a, b| {
        b.version
            .cmp(&a.version)
            .then_with(|| a.edition.cmp(&b.edition))
    });

    let mut seen_real = HashSet::new();
    let mut results = Vec::new();
    for winner in per_edition_winners {
        let real = fs::canonicalize(&winner.path).unwrap_or_else(|_| winner.path.clone());
        if seen_real.insert(real) {
            results.push(VsCodeCliCandidate {
                path: winner.path,
                edition: winner.edition,
                kind: VsCodeCliKind::Cli,
                metadata_version: None,
            });
        }
    }
    results
}

fn copilot_runtime_platform() -> Option<(&'static str, &'static str)> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        Some(("win32-x64", "copilot-runtime.exe"))
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        Some(("win32-arm64", "copilot-runtime.exe"))
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some(("darwin-arm64", "copilot-runtime"))
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        Some(("darwin-x64", "copilot-runtime"))
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some(("linux-x64", "copilot-runtime"))
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        Some(("linux-arm64", "copilot-runtime"))
    }
    #[cfg(not(any(
        all(
            target_os = "windows",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "macos",
            any(target_arch = "aarch64", target_arch = "x86_64")
        ),
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    )))]
    {
        None
    }
}

fn push_unique_install_root(
    roots: &mut Vec<(VsCodeEdition, PathBuf)>,
    seen: &mut HashSet<String>,
    edition: VsCodeEdition,
    root: PathBuf,
) {
    if root.as_os_str().is_empty() {
        return;
    }
    let normalized = root
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string();
    if normalized.is_empty() {
        return;
    }
    #[cfg(windows)]
    let key = format!("{edition:?}:{}", normalized.to_ascii_lowercase());
    #[cfg(not(windows))]
    let key = format!("{edition:?}:{normalized}");
    if seen.insert(key) {
        roots.push((edition, root));
    }
}

fn infer_test_root_edition(path: &Path) -> VsCodeEdition {
    if path
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("insiders")
    {
        VsCodeEdition::Insiders
    } else {
        VsCodeEdition::Stable
    }
}

fn vscode_install_roots() -> Vec<(VsCodeEdition, PathBuf)> {
    // 严格测试隔离守卫：设置了 CC_SWITCH_TEST_HOME 时绝不读取宿主机真实注册表、
    // 宿主机 PATH、Program Files 或 /Applications。
    if crate::config::test_home_override().is_some() {
        let Some(raw) = std::env::var_os("CC_SWITCH_TEST_VSCODE_DIRS") else {
            return Vec::new();
        };
        let mut roots = Vec::new();
        let mut seen = HashSet::new();
        for dir in std::env::split_paths(&raw) {
            if dir.as_os_str().is_empty() {
                continue;
            }
            let edition = infer_test_root_edition(&dir);
            push_unique_install_root(&mut roots, &mut seen, edition, dir);
        }
        return roots;
    }

    collect_platform_vscode_install_roots()
}

#[cfg(any(target_os = "windows", test))]
fn classify_vscode_display_name(name: &str) -> Option<VsCodeEdition> {
    let lower = name.trim().to_ascii_lowercase();
    let base = lower.strip_suffix("(user)").unwrap_or(&lower).trim();
    match base {
        "microsoft visual studio code" => Some(VsCodeEdition::Stable),
        "microsoft visual studio code insiders" | "microsoft visual studio code - insiders" => {
            Some(VsCodeEdition::Insiders)
        }
        _ => None,
    }
}

#[cfg(any(target_os = "windows", test))]
fn trim_registry_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(PathBuf::from(trimmed))
}

#[cfg(any(target_os = "windows", test))]
fn extract_executable_from_command(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        let end = after_quote.find('"')?;
        return trim_registry_path(&after_quote[..end]);
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(idx) = lower.find(".exe") {
        return trim_registry_path(&trimmed[..idx + 4]);
    }
    let first = trimmed.split_whitespace().next()?;
    trim_registry_path(first)
}

#[cfg(any(target_os = "windows", test))]
fn windows_path_parent(path: &Path) -> Option<PathBuf> {
    let s = path.to_string_lossy();
    let trimmed = s.trim_end_matches(['\\', '/']);
    let idx = trimmed.rfind(['\\', '/'])?;
    if idx == 0 {
        return None;
    }
    Some(PathBuf::from(&trimmed[..idx]))
}

#[cfg(any(target_os = "windows", test))]
fn extract_install_root_from_registry_values(
    install_location: Option<&str>,
    display_icon: Option<&str>,
    uninstall_string: Option<&str>,
) -> Option<PathBuf> {
    if let Some(loc) = install_location.and_then(trim_registry_path) {
        return Some(loc);
    }
    if let Some(icon) = display_icon {
        let without_index = match icon.rsplit_once(',') {
            Some((head, tail))
                if !tail.trim().is_empty()
                    && tail.trim().chars().all(|c| c.is_ascii_digit() || c == '-') =>
            {
                head
            }
            _ => icon,
        };
        if let Some(icon_path) = trim_registry_path(without_index) {
            if let Some(parent) = windows_path_parent(&icon_path) {
                return Some(parent);
            }
        }
    }
    if let Some(uninstall) = uninstall_string.and_then(extract_executable_from_command) {
        if let Some(parent) = windows_path_parent(&uninstall) {
            return Some(parent);
        }
    }
    None
}

#[cfg(any(target_os = "windows", test))]
fn windows_install_root_from_path_dir(dir: &Path) -> PathBuf {
    if dir
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("bin"))
    {
        dir.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| dir.to_path_buf())
    } else {
        dir.to_path_buf()
    }
}

#[cfg(any(target_os = "windows", test))]
fn collect_windows_path_vscode_roots(path_str: &str) -> Vec<(VsCodeEdition, PathBuf)> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for dir in std::env::split_paths(path_str) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let has_stable = dir.join("code.cmd").is_file() || dir.join("code.exe").is_file();
        if has_stable {
            push_unique_install_root(
                &mut roots,
                &mut seen,
                VsCodeEdition::Stable,
                windows_install_root_from_path_dir(&dir),
            );
        }
        let has_insiders =
            dir.join("code-insiders.cmd").is_file() || dir.join("code-insiders.exe").is_file();
        if has_insiders {
            push_unique_install_root(
                &mut roots,
                &mut seen,
                VsCodeEdition::Insiders,
                windows_install_root_from_path_dir(&dir),
            );
        }
    }
    roots
}

#[cfg(target_os = "windows")]
fn collect_windows_registry_vscode_roots() -> Vec<(VsCodeEdition, PathBuf)> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    const UNINSTALL_KEYS: &[(winreg::HKEY, &str)] = &[
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];

    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for &(hive, subkey) in UNINSTALL_KEYS {
        let Ok(root_key) = RegKey::predef(hive).open_subkey(subkey) else {
            continue;
        };
        for name in root_key.enum_keys().filter_map(Result::ok) {
            let Ok(app_key) = root_key.open_subkey(&name) else {
                continue;
            };
            let Ok(display_name) = app_key.get_value::<String, _>("DisplayName") else {
                continue;
            };
            let Some(edition) = classify_vscode_display_name(&display_name) else {
                continue;
            };
            let install_location = app_key.get_value::<String, _>("InstallLocation").ok();
            let display_icon = app_key.get_value::<String, _>("DisplayIcon").ok();
            let uninstall_string = app_key.get_value::<String, _>("UninstallString").ok();
            if let Some(root) = extract_install_root_from_registry_values(
                install_location.as_deref(),
                display_icon.as_deref(),
                uninstall_string.as_deref(),
            ) {
                push_unique_install_root(&mut roots, &mut seen, edition, root);
            }
        }
    }
    roots
}

#[cfg(target_os = "windows")]
fn collect_platform_vscode_install_roots() -> Vec<(VsCodeEdition, PathBuf)> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();

    // 1. 有效 PATH（含注册表 PATH 合并）
    let effective_path = crate::commands::effective_path_string();
    for (edition, root) in collect_windows_path_vscode_roots(&effective_path) {
        push_unique_install_root(&mut roots, &mut seen, edition, root);
    }

    // 2. Windows 卸载注册表（支持任意自定义盘符与路径）
    for (edition, root) in collect_windows_registry_vscode_roots() {
        push_unique_install_root(&mut roots, &mut seen, edition, root);
    }

    // 3. 标准默认安装目录兜底
    if let Some(local_appdata) = std::env::var_os("LOCALAPPDATA") {
        let programs = PathBuf::from(local_appdata).join("Programs");
        push_unique_install_root(
            &mut roots,
            &mut seen,
            VsCodeEdition::Stable,
            programs.join("Microsoft VS Code"),
        );
        push_unique_install_root(
            &mut roots,
            &mut seen,
            VsCodeEdition::Insiders,
            programs.join("Microsoft VS Code Insiders"),
        );
    }
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(env_key) {
            let base = PathBuf::from(base);
            push_unique_install_root(
                &mut roots,
                &mut seen,
                VsCodeEdition::Stable,
                base.join("Microsoft VS Code"),
            );
            push_unique_install_root(
                &mut roots,
                &mut seen,
                VsCodeEdition::Insiders,
                base.join("Microsoft VS Code Insiders"),
            );
        }
    }

    roots
}

#[cfg(target_os = "macos")]
fn collect_platform_vscode_install_roots() -> Vec<(VsCodeEdition, PathBuf)> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    let home = crate::config::get_home_dir();

    push_unique_install_root(
        &mut roots,
        &mut seen,
        VsCodeEdition::Stable,
        PathBuf::from("/Applications/Visual Studio Code.app/Contents"),
    );
    if !home.as_os_str().is_empty() {
        push_unique_install_root(
            &mut roots,
            &mut seen,
            VsCodeEdition::Stable,
            home.join("Applications/Visual Studio Code.app/Contents"),
        );
    }
    push_unique_install_root(
        &mut roots,
        &mut seen,
        VsCodeEdition::Insiders,
        PathBuf::from("/Applications/Visual Studio Code - Insiders.app/Contents"),
    );
    if !home.as_os_str().is_empty() {
        push_unique_install_root(
            &mut roots,
            &mut seen,
            VsCodeEdition::Insiders,
            home.join("Applications/Visual Studio Code - Insiders.app/Contents"),
        );
    }
    roots
}

#[cfg(target_os = "linux")]
fn collect_platform_vscode_install_roots() -> Vec<(VsCodeEdition, PathBuf)> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();

    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            for (bin_name, edition) in [
                ("code", VsCodeEdition::Stable),
                ("code-insiders", VsCodeEdition::Insiders),
            ] {
                let candidate = dir.join(bin_name);
                if !candidate.is_file() {
                    continue;
                }
                let real = fs::canonicalize(&candidate).unwrap_or(candidate);
                if let Some(parent) = real.parent() {
                    let root = if parent.file_name().and_then(|n| n.to_str()) == Some("bin") {
                        parent.parent().unwrap_or(parent)
                    } else {
                        parent
                    };
                    push_unique_install_root(&mut roots, &mut seen, edition, root.to_path_buf());
                }
            }
        }
    }

    for (edition, path) in [
        (VsCodeEdition::Stable, "/usr/share/code"),
        (VsCodeEdition::Stable, "/opt/visual-studio-code"),
        (VsCodeEdition::Insiders, "/usr/share/code-insiders"),
        (VsCodeEdition::Insiders, "/opt/visual-studio-code-insiders"),
    ] {
        push_unique_install_root(&mut roots, &mut seen, edition, PathBuf::from(path));
    }
    roots
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn collect_platform_vscode_install_roots() -> Vec<(VsCodeEdition, PathBuf)> {
    Vec::new()
}

fn is_valid_vscode_app_dir(app_dir: &Path) -> bool {
    let product_path = app_dir.join("product.json");
    let Ok(metadata) = fs::metadata(&product_path) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() > MAX_PRODUCT_JSON_BYTES {
        return false;
    }
    let Ok(bytes) = fs::read(&product_path) else {
        return false;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return false;
    };

    if let Some(app_name) = value
        .get("applicationName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return app_name.eq_ignore_ascii_case("code")
            || app_name.eq_ignore_ascii_case("code-insiders");
    }

    if let Some(name_long) = value
        .get("nameLong")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let lower = name_long.to_ascii_lowercase();
        return lower.contains("visual studio code") && !lower.contains("exploration");
    }

    if let Some(name_short) = value
        .get("nameShort")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let lower = name_short.to_ascii_lowercase();
        return lower == "code"
            || lower == "code - insiders"
            || (lower.contains("visual studio code") && !lower.contains("exploration"));
    }

    // 缺少标识字段时兼容放行
    true
}

fn resolve_vscode_app_dirs(root: &Path) -> Vec<PathBuf> {
    if !root.is_dir() {
        return Vec::new();
    }

    let mut dirs = Vec::new();
    let mut seen_real = HashSet::new();

    // 1. 直连布局（Windows / Linux `<root>/resources/app`、macOS `<root>/Resources/app`）
    for rel in ["resources/app", "Resources/app"] {
        let candidate = join_slash_rel(root, rel);
        if candidate.is_dir() && is_valid_vscode_app_dir(&candidate) {
            let real = fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
            if seen_real.insert(real) {
                dirs.push(candidate);
            }
        }
    }

    // 2. VS Code 1.150+ 提交哈希子目录布局（`<root>/<commit_hash>/resources/app`），按子目录修改时间降序
    if let Ok(entries) = fs::read_dir(root) {
        let mut subdirs: Vec<(Option<SystemTime>, String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let subdir = entry.path();
            if !subdir.is_dir() {
                continue;
            }
            let candidate = subdir.join("resources").join("app");
            if !candidate.is_dir() || !is_valid_vscode_app_dir(&candidate) {
                continue;
            }
            let modified = fs::metadata(&subdir)
                .ok()
                .and_then(|meta| meta.modified().ok());
            let name = entry.file_name().to_string_lossy().into_owned();
            subdirs.push((modified, name, candidate));
        }
        subdirs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        for (_, _, candidate) in subdirs {
            let real = fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
            if seen_real.insert(real) {
                dirs.push(candidate);
            }
        }
    }

    dirs
}

#[cfg(target_os = "windows")]
fn read_windows_pe_file_version(path: &Path) -> Option<String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };

    const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;

    let wide_path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut handle: u32 = 0;
    // SAFETY: `wide_path` is NUL-terminated UTF-16 and `handle` is a valid out-pointer.
    let size = unsafe { GetFileVersionInfoSizeW(wide_path.as_ptr(), &mut handle) };
    if size == 0 {
        return None;
    }

    let mut buffer = vec![0u8; size as usize];
    // SAFETY: `buffer` has length `size` matching `GetFileVersionInfoSizeW`.
    let ok = unsafe {
        GetFileVersionInfoW(
            wide_path.as_ptr(),
            0,
            size,
            buffer.as_mut_ptr().cast::<c_void>(),
        )
    };
    if ok == 0 {
        return None;
    }

    let root_block: [u16; 2] = [b'\\' as u16, 0];
    let mut value_ptr: *mut c_void = std::ptr::null_mut();
    let mut value_len: u32 = 0;
    // SAFETY: `buffer` holds the version resource loaded above, `root_block` is NUL-terminated.
    let ok = unsafe {
        VerQueryValueW(
            buffer.as_ptr().cast::<c_void>(),
            root_block.as_ptr(),
            &mut value_ptr,
            &mut value_len,
        )
    };
    if ok == 0
        || value_ptr.is_null()
        || (value_len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
    {
        return None;
    }

    // SAFETY: Checked non-null and length >= size_of::<VS_FIXEDFILEINFO>(); `read_unaligned`
    // avoids any alignment assumption on the buffer offset returned by `VerQueryValueW`.
    let info = unsafe { std::ptr::read_unaligned(value_ptr.cast::<VS_FIXEDFILEINFO>()) };
    if info.dwSignature != VS_FFI_SIGNATURE {
        return None;
    }

    let file_ver = (
        (info.dwFileVersionMS >> 16) & 0xffff,
        info.dwFileVersionMS & 0xffff,
        (info.dwFileVersionLS >> 16) & 0xffff,
    );
    let (major, minor, build) = if file_ver != (0, 0, 0) {
        file_ver
    } else {
        (
            (info.dwProductVersionMS >> 16) & 0xffff,
            info.dwProductVersionMS & 0xffff,
            (info.dwProductVersionLS >> 16) & 0xffff,
        )
    };
    if (major, minor, build) == (0, 0, 0) {
        return None;
    }
    Some(format!("{major}.{minor}.{build}"))
}

fn normalize_metadata_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_string())
}

fn read_package_json_version(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let raw = value.get("version")?.as_str()?;
    normalize_metadata_version(raw)
}

fn extract_copilot_runtime_version(runtime_path: &Path, app_dir: &Path) -> String {
    #[cfg(target_os = "windows")]
    if let Some(pe_version) = read_windows_pe_file_version(runtime_path) {
        return pe_version;
    }

    // 回退 1：同级 `@microsoft/copilot-sdk-<platform>/package.json`
    // 路径形态为 `<pkg>/prebuilds/<platform>/<runtime_bin>`
    if let Some(pkg_dir) = runtime_path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
    {
        if let Some(version) = read_package_json_version(&pkg_dir.join("package.json")) {
            return version;
        }
    }

    // 回退 2：`<app_dir>/extensions/copilot/package.json`
    if let Some(version) = read_package_json_version(
        &app_dir
            .join("extensions")
            .join("copilot")
            .join("package.json"),
    ) {
        return version;
    }

    "built-in".to_string()
}

fn discover_copilot_runtime_in_install_roots(
    roots: &[(VsCodeEdition, PathBuf)],
) -> Vec<VsCodeCliCandidate> {
    let Some((platform, runtime_bin)) = copilot_runtime_platform() else {
        return Vec::new();
    };

    let rel_candidates = [
        format!("node_modules.asar.unpacked/@microsoft/copilot-sdk-{platform}/prebuilds/{platform}/{runtime_bin}"),
        format!("node_modules/@microsoft/copilot-sdk-{platform}/prebuilds/{platform}/{runtime_bin}"),
    ];

    let mut found: Vec<VsCodeCliCandidate> = Vec::new();
    let mut seen_editions: HashSet<VsCodeEdition> = HashSet::new();
    let mut seen_real: HashSet<PathBuf> = HashSet::new();

    for (edition, root) in roots {
        if seen_editions.contains(edition) {
            continue;
        }
        'app_dirs: for app_dir in resolve_vscode_app_dirs(root) {
            for rel in &rel_candidates {
                let candidate_path = join_slash_rel(&app_dir, rel);
                if !candidate_path.is_file() {
                    continue;
                }
                let real =
                    fs::canonicalize(&candidate_path).unwrap_or_else(|_| candidate_path.clone());
                if !seen_real.insert(real) {
                    continue;
                }
                let version = extract_copilot_runtime_version(&candidate_path, &app_dir);
                seen_editions.insert(*edition);
                found.push(VsCodeCliCandidate {
                    path: candidate_path,
                    edition: *edition,
                    kind: VsCodeCliKind::HeadlessRuntime,
                    metadata_version: Some(version),
                });
                break 'app_dirs;
            }
        }
    }

    found.sort_by_key(|c| c.edition);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{EnvVars, TestHome};
    use serial_test::serial;

    fn write_file(path: &Path, contents: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    #[test]
    fn is_vscode_managed_path_matches_extensions_and_runtime_only() {
        assert!(is_vscode_managed_path(Path::new(
            r"C:\Users\alice\.vscode\extensions\anthropic.claude-code-2.1.346-win32-x64\resources\native-binary\claude.exe"
        )));
        assert!(is_vscode_managed_path(Path::new(
            "/Users/alice/.vscode-insiders/extensions/openai.chatgpt-26.1201.41126-darwin-arm64/bin/macos-aarch64/codex"
        )));
        assert!(is_vscode_managed_path(Path::new(
            r"D:\Program Files (x86)\Microsoft VS Code\c1c08d4bc3\resources\app\node_modules.asar.unpacked\@microsoft\copilot-sdk-win32-x64\prebuilds\win32-x64\copilot-runtime.exe"
        )));
        assert!(is_vscode_managed_path(Path::new(
            "/Applications/Visual Studio Code.app/Contents/Resources/app/node_modules/@microsoft/copilot-sdk-darwin-arm64/prebuilds/darwin-arm64/copilot-runtime"
        )));

        // 第三方编辑器与常规独立安装不匹配
        assert!(!is_vscode_managed_path(Path::new(
            r"C:\Users\alice\.cursor\extensions\anthropic.claude-code-2.1.346\resources\native-binary\claude.exe"
        )));
        assert!(!is_vscode_managed_path(Path::new(
            "/Users/alice/.nvm/versions/node/v22/bin/claude"
        )));
        assert!(!is_vscode_managed_path(Path::new(
            r"D:\Program Files (x86)\Microsoft VS Code\bin\copilot-shim\copilot.exe"
        )));
    }

    #[test]
    fn classify_vscode_display_name_excludes_forks_and_exploration() {
        assert_eq!(
            classify_vscode_display_name("Microsoft Visual Studio Code"),
            Some(VsCodeEdition::Stable)
        );
        assert_eq!(
            classify_vscode_display_name("Microsoft Visual Studio Code (User)"),
            Some(VsCodeEdition::Stable)
        );
        assert_eq!(
            classify_vscode_display_name("Microsoft Visual Studio Code Insiders"),
            Some(VsCodeEdition::Insiders)
        );
        assert_eq!(
            classify_vscode_display_name("Microsoft Visual Studio Code - Insiders (User)"),
            Some(VsCodeEdition::Insiders)
        );

        for rejected in [
            "Cursor",
            "Windsurf",
            "Trae",
            "VSCodium",
            "Microsoft Visual Studio Code Exploration",
            "Microsoft Visual Studio Code - Exploration (User)",
            "Visual Studio Community 2022",
        ] {
            assert_eq!(classify_vscode_display_name(rejected), None, "{rejected}");
        }
    }

    #[test]
    fn extract_install_root_from_registry_values_supports_fallbacks() {
        assert_eq!(
            extract_install_root_from_registry_values(
                Some(r#""D:\Program Files (x86)\Microsoft VS Code""#),
                None,
                None,
            ),
            Some(PathBuf::from(r"D:\Program Files (x86)\Microsoft VS Code"))
        );
        assert_eq!(
            extract_install_root_from_registry_values(
                None,
                Some(r"D:\Program Files (x86)\Microsoft VS Code\Code.exe,0"),
                None,
            ),
            Some(PathBuf::from(r"D:\Program Files (x86)\Microsoft VS Code"))
        );
        assert_eq!(
            extract_install_root_from_registry_values(
                None,
                None,
                Some(r#""D:\Program Files (x86)\Microsoft VS Code\unins000.exe" /SILENT"#),
            ),
            Some(PathBuf::from(r"D:\Program Files (x86)\Microsoft VS Code"))
        );
    }

    #[test]
    fn extension_discovery_filters_obsolete_sorts_versions_and_prefers_stable_on_tie() {
        let dir = tempfile::tempdir().unwrap();
        let stable_ext = join_slash_rel(dir.path(), ".vscode/extensions");
        let insiders_ext = join_slash_rel(dir.path(), ".vscode-insiders/extensions");
        let claude_rel = extension_tool_spec("claude").unwrap().relative_binaries[0];

        // 三个版本：2.1.99（旧）、2.1.346（有效最高）、2.1.400（标记为 .obsolete 应过滤）
        let older = join_slash_rel(
            &stable_ext.join("anthropic.claude-code-2.1.99-win32-x64"),
            claude_rel,
        );
        let active = join_slash_rel(
            &stable_ext.join("anthropic.claude-code-2.1.346-win32-x64"),
            claude_rel,
        );
        let obsolete = join_slash_rel(
            &stable_ext.join("anthropic.claude-code-2.1.400-win32-x64"),
            claude_rel,
        );
        write_file(&older, b"old");
        write_file(&active, b"active");
        write_file(&obsolete, b"obsolete");
        write_file(
            &stable_ext.join(".obsolete"),
            br#"{"anthropic.claude-code-2.1.400-win32-x64": true, "anthropic.claude-code-2.1.346-win32-x64": false}"#,
        );

        // Insiders 同版本号 2.1.346 -> Stable 应排在 Insiders 前面
        let insiders_same = join_slash_rel(
            &insiders_ext.join("anthropic.claude-code-2.1.346-win32-x64"),
            claude_rel,
        );
        write_file(&insiders_same, b"insiders");

        let candidates = discover_extension_candidates_in_roots(
            "claude",
            &[
                (VsCodeEdition::Stable, stable_ext.clone()),
                (VsCodeEdition::Insiders, insiders_ext.clone()),
            ],
        );
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].edition, VsCodeEdition::Stable);
        assert_eq!(candidates[0].path, active);
        #[cfg(target_os = "windows")]
        assert!(!candidates[0].path.to_string_lossy().contains('/'));
        assert_eq!(candidates[0].kind, VsCodeCliKind::Cli);
        assert_eq!(candidates[0].metadata_version, None);
        assert_eq!(candidates[1].edition, VsCodeEdition::Insiders);
        assert_eq!(candidates[1].path, insiders_same);

        // Insiders 有更高版本时优先于 Stable
        let insiders_newer = join_slash_rel(
            &insiders_ext.join("anthropic.claude-code-2.2.0-win32-x64"),
            claude_rel,
        );
        write_file(&insiders_newer, b"insiders-newer");
        let candidates = discover_extension_candidates_in_roots(
            "claude",
            &[
                (VsCodeEdition::Stable, stable_ext),
                (VsCodeEdition::Insiders, insiders_ext),
            ],
        );
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].edition, VsCodeEdition::Insiders);
        assert_eq!(candidates[0].path, insiders_newer);
        assert_eq!(candidates[1].edition, VsCodeEdition::Stable);
        assert_eq!(candidates[1].path, active);
    }

    #[test]
    fn codex_extension_discovery_matches_platform_and_fallback_layout() {
        let dir = tempfile::tempdir().unwrap();
        let stable_ext = join_slash_rel(dir.path(), ".vscode/extensions");
        let spec = extension_tool_spec("codex").unwrap();
        let primary_rel = spec.relative_binaries[0];
        let fallback_rel = *spec.relative_binaries.last().unwrap();

        let fallback_bin = join_slash_rel(
            &stable_ext.join("openai.chatgpt-26.1100.1-win32-x64"),
            fallback_rel,
        );
        let primary_bin = join_slash_rel(
            &stable_ext.join("openai.chatgpt-26.1201.41126-win32-x64"),
            primary_rel,
        );
        write_file(&fallback_bin, b"old");
        write_file(&primary_bin, b"new");

        let found =
            discover_extension_candidates_in_roots("codex", &[(VsCodeEdition::Stable, stable_ext)]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, primary_bin);
    }

    #[test]
    fn copilot_runtime_supports_commit_hash_layout_rejects_third_party_and_reads_package_version() {
        let Some((platform, runtime_bin)) = copilot_runtime_platform() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();

        // 1. 合法的 VS Code 1.150 提交哈希子目录布局
        let vscode_root = dir.path().join("Microsoft VS Code");
        let app_dir = join_slash_rel(&vscode_root, "c1c08d4bc3/resources/app");
        write_file(
            &app_dir.join("product.json"),
            br#"{"nameShort": "Code", "nameLong": "Visual Studio Code", "applicationName": "code"}"#,
        );
        let sdk_dir = join_slash_rel(
            &app_dir,
            &format!("node_modules.asar.unpacked/@microsoft/copilot-sdk-{platform}"),
        );
        write_file(
            &sdk_dir.join("package.json"),
            br#"{"name": "@microsoft/copilot-sdk", "version": "1.0.122"}"#,
        );
        let runtime_path = sdk_dir.join("prebuilds").join(platform).join(runtime_bin);
        write_file(&runtime_path, b"not-a-pe-so-fallback-to-package-json");

        // 2. 第三方分支编辑器（Cursor）即使目录结构一致也必须拒绝
        let cursor_root = dir.path().join("Cursor");
        let cursor_app = join_slash_rel(&cursor_root, "resources/app");
        write_file(
            &cursor_app.join("product.json"),
            br#"{"nameShort": "Cursor", "applicationName": "cursor"}"#,
        );
        let cursor_runtime = join_slash_rel(
            &cursor_app,
            &format!("node_modules/@microsoft/copilot-sdk-{platform}/prebuilds/{platform}"),
        )
        .join(runtime_bin);
        write_file(&cursor_runtime, b"cursor-runtime");

        let found = discover_copilot_runtime_in_install_roots(&[
            (VsCodeEdition::Stable, cursor_root),
            (VsCodeEdition::Stable, vscode_root),
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, runtime_path);
        #[cfg(target_os = "windows")]
        assert!(!found[0].path.to_string_lossy().contains('/'));
        assert_eq!(found[0].edition, VsCodeEdition::Stable);
        assert_eq!(found[0].kind, VsCodeCliKind::HeadlessRuntime);
        assert_eq!(found[0].metadata_version.as_deref(), Some("1.0.122"));
    }

    #[test]
    #[serial]
    fn test_home_isolation_blocks_host_vscode_and_honors_override_dirs() {
        let Some((platform, runtime_bin)) = copilot_runtime_platform() else {
            return;
        };
        let home = TestHome::new();
        let _clear = EnvVars::new().remove("CC_SWITCH_TEST_VSCODE_DIRS");

        // 空隔离环境下不应命中宿主机真实 VS Code / 扩展
        assert!(discover_vscode_cli_candidates("claude").is_empty());
        assert!(discover_vscode_cli_candidates("codex").is_empty());
        assert!(discover_vscode_cli_candidates("copilot").is_empty());
        assert!(!has_vscode_headless_copilot_runtime());

        // 设置 CC_SWITCH_TEST_VSCODE_DIRS 后可命中夹具中的内置 copilot-runtime
        let fake_vscode = home.path().join("FakeVSCode");
        let app_dir = join_slash_rel(&fake_vscode, "abc1234567/resources/app");
        write_file(
            &app_dir.join("product.json"),
            br#"{"applicationName": "code"}"#,
        );
        let sdk_dir = join_slash_rel(
            &app_dir,
            &format!("node_modules/@microsoft/copilot-sdk-{platform}"),
        );
        write_file(&sdk_dir.join("package.json"), br#"{"version": "1.2.3"}"#);
        let runtime = sdk_dir.join("prebuilds").join(platform).join(runtime_bin);
        write_file(&runtime, b"fixture-runtime");

        let _override_dirs = EnvVars::new().set("CC_SWITCH_TEST_VSCODE_DIRS", &fake_vscode);
        let found = discover_vscode_cli_candidates("copilot");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, VsCodeCliKind::HeadlessRuntime);
        assert_eq!(found[0].metadata_version.as_deref(), Some("1.2.3"));
        assert!(has_vscode_headless_copilot_runtime());
        assert!(discover_runnable_vscode_cli("copilot").is_none());

        // 若扩展目录存在真实可运行 copilot CLI，则优先返回 Cli 且不回退 HeadlessRuntime；
        // 同时无关的 `github.copilot-labs-*` 扩展不得命中 `github.copilot-` 前缀。
        let copilot_rel = extension_tool_spec("copilot").unwrap().relative_binaries[0];
        let unrelated_labs = join_slash_rel(
            &join_slash_rel(home.path(), ".vscode/extensions/github.copilot-labs-0.15.0"),
            copilot_rel,
        );
        write_file(&unrelated_labs, b"unrelated-labs");
        assert!(discover_runnable_vscode_cli("copilot").is_none());
        assert!(has_vscode_headless_copilot_runtime());

        let ext_cli = join_slash_rel(
            &join_slash_rel(home.path(), ".vscode/extensions/github.copilot-chat-0.30.0"),
            copilot_rel,
        );
        write_file(&ext_cli, b"real-cli");
        let found = discover_vscode_cli_candidates("copilot");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, VsCodeCliKind::Cli);
        assert_eq!(found[0].path, ext_cli);
        assert_eq!(discover_runnable_vscode_cli("copilot"), Some(ext_cli));
        assert!(!has_vscode_headless_copilot_runtime());
    }

    #[test]
    fn windows_path_vscode_roots_strip_bin_directory() {
        let dir = tempfile::tempdir().unwrap();
        let stable_bin = dir.path().join("Microsoft VS Code").join("bin");
        let insiders_bin = dir.path().join("Microsoft VS Code Insiders").join("bin");
        write_file(&stable_bin.join("code.cmd"), b"");
        write_file(&insiders_bin.join("code-insiders.cmd"), b"");

        let joined = std::env::join_paths([&stable_bin, &insiders_bin]).unwrap();
        let roots = collect_windows_path_vscode_roots(&joined.to_string_lossy());
        assert_eq!(
            roots,
            vec![
                (VsCodeEdition::Stable, dir.path().join("Microsoft VS Code")),
                (
                    VsCodeEdition::Insiders,
                    dir.path().join("Microsoft VS Code Insiders")
                ),
            ]
        );
    }
}
