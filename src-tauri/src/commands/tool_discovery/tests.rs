use super::*;

/// 探测 helper 正常路径：spawn（含 pre_exec setsid）能启动、输出能捕获。
#[cfg(not(target_os = "windows"))]
#[test]
fn probe_version_command_captures_healthy_tool_output() {
    let out = run_probe_version_command(Path::new("/bin/echo"), std::ffi::OsStr::new(""))
        .expect("probe of /bin/echo should succeed");
    assert!(out.status.success());
}

/// 锚定落空后的兜底：认不出渠道的原生可执行文件不再退回裸 `npm i -g`（#7650），
/// 脚本 shim / node_modules 里的入口 / 定位不到默认那处仍保持静态命令。
mod unmanaged_native_update {
    use super::super::*;

    const MACH_O_64: [u8; 4] = [0xcf, 0xfa, 0xed, 0xfe];

    fn installed(
        dir: &tempfile::TempDir,
        rel: &str,
        bytes: &[u8],
        is_default: bool,
    ) -> ToolInstallation {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        ToolInstallation {
            path: path.to_string_lossy().to_string(),
            version: Some("1.0.0".to_string()),
            runnable: true,
            error: None,
            exited_with_error: false,
            source: infer_install_source(&path).to_string(),
            is_path_default: is_default,
            real: path,
        }
    }

    #[test]
    fn resolve_update_command_guards_unmanaged_native_binaries() {
        let dir = tempfile::tempdir().unwrap();

        let codex = installed(&dir, "nix-profile/bin/codex", &MACH_O_64, true);
        assert_eq!(
            resolve_update_command("codex", &[codex]),
            UpdateCommand::Unmanaged
        );
        let copilot = installed(&dir, "bin/copilot", b"\x7fELF\x02\x01\x01", true);
        assert_eq!(
            resolve_update_command("copilot", &[copilot]),
            UpdateCommand::Unmanaged
        );

        let expected_static = UpdateCommand::Static(static_fallback_command("codex"));
        let shim = installed(
            &dir,
            ".asdf/shims/codex",
            b"#!/usr/bin/env bash\nexec asdf exec codex \"$@\"\n",
            true,
        );
        assert_eq!(resolve_update_command("codex", &[shim]), expected_static);

        let bundled = installed(
            &dir,
            "prefix/lib/node_modules/@openai/codex/bin/codex",
            &MACH_O_64,
            true,
        );
        assert_eq!(resolve_update_command("codex", &[bundled]), expected_static);

        let a = installed(&dir, "a/bin/codex", &MACH_O_64, false);
        let b = installed(&dir, "b/bin/codex", &MACH_O_64, false);
        assert_eq!(resolve_update_command("codex", &[a, b]), expected_static);
    }

    #[test]
    fn native_executable_magic() {
        let dir = tempfile::tempdir().unwrap();
        let cases: [(&str, &[u8], bool); 7] = [
            ("elf", b"\x7fELF\x02", true),
            ("macho", &MACH_O_64, true),
            ("fat", &[0xca, 0xfe, 0xba, 0xbe], true),
            ("pe.exe", b"MZ\x90\x00", true),
            ("script", b"#!/bin/sh\n", false),
            ("cmd-shim.cmd", b"@ECHO off\r\n", false),
            ("short", b"MZ", false),
        ];
        for (name, bytes, expected) in cases {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(is_native_executable(&path), expected, "{name}");
        }
        assert!(!is_native_executable(&dir.path().join("missing")));
    }
}

// Runs on Windows too: there a multi-segment join keeps the `/`.
#[test]
fn home_search_paths_use_native_separators() {
    // `PathBuf` equality ignores the separator, so compare the raw strings:
    // on Windows `home.join(".local/bin")` displays as `...\.local/bin` (#10454).
    let home = crate::config::get_home_dir();
    let paths = build_tool_search_paths("claude");
    for expected in [
        home.join(".local").join("bin"),
        home.join(".npm-global").join("bin"),
        home.join("n").join("bin"),
        home.join(".volta").join("bin"),
    ] {
        assert!(
            paths
                .iter()
                .any(|path| path.as_os_str() == expected.as_os_str()),
            "missing {}",
            expected.display()
        );
    }
}

#[test]
fn infer_install_source_classifies_channels() {
    for (path, expected) in [
        ("/opt/homebrew/Caskroom/codex/0.146.0/bin/codex", "homebrew"),
        ("/usr/local/Caskroom/codex/0.146.0/bin/codex", "homebrew"),
        ("/usr/local/bin/codex", "system"),
        ("/Users/me/.volta/bin/codex", "volta"),
        (r"C:\Users\me\AppData\Local\Volta\bin\codex.exe", "volta"),
        (r"C:\Users\me\AppData\Local\pnpm\codex.cmd", "pnpm"),
        (
            r"C:\Users\me\AppData\Roaming\nvm\v22.0.0\codex.cmd",
            "system",
        ),
        (r"C:\Users\me\scoop\shims\codex.cmd", "scoop"),
    ] {
        assert_eq!(infer_install_source(Path::new(path)), expected, "{path}");
    }

    // Intel Cask 的 PATH 入口在 `/usr/local/bin`，须按真身归入 homebrew；
    // nvm shim 仍按 launcher 归类，不能被真身路径抢走。
    assert_eq!(
        infer_install_source_for_install(
            Path::new("/usr/local/bin/codex"),
            Path::new("/usr/local/Caskroom/codex/0.146.0/bin/codex"),
        ),
        "homebrew"
    );
    assert_eq!(
        infer_install_source_for_install(
            Path::new("/Users/me/.nvm/versions/node/v22.0.0/bin/codex"),
            Path::new(
                "/Users/me/.nvm/versions/node/v22.0.0/lib/node_modules/@openai/codex/bin/codex.js"
            ),
        ),
        "nvm"
    );
}

#[cfg(not(target_os = "windows"))]
mod anchored_upgrade {
    use super::super::*;
    use std::path::Path;

    fn inst(path: &str, is_default: bool) -> ToolInstallation {
        ToolInstallation {
            path: path.to_string(),
            version: None,
            runnable: true,
            error: None,
            exited_with_error: false,
            source: infer_install_source(Path::new(path)).to_string(),
            is_path_default: is_default,
            real: PathBuf::from(path),
        }
    }

    #[test]
    fn anchored_command_by_install_channel() {
        let codex_standalone_custom = format!(
            "CODEX_NON_INTERACTIVE=1 CODEX_INSTALL_DIR='/opt/tools/codex bin' CODEX_HOME='/data/codex-home' {CODEX_INSTALL_UNIX}"
        );

        let cases: &[(&str, &str, &str, Option<&str>)] = &[
            // Native self-update / official installer rerun
            (
                "claude",
                "/Users/me/.local/bin/claude",
                "/Users/me/.local/share/claude/versions/2.1.146",
                Some("/Users/me/.local/bin/claude update"),
            ),
            (
                "agy",
                "/opt/homebrew/bin/agy",
                "/opt/homebrew/Caskroom/antigravity-cli/1.3.4/antigravity",
                Some("/opt/homebrew/bin/agy update"),
            ),
            (
                "codex",
                "/opt/tools/codex bin/codex",
                "/data/codex-home/packages/standalone/releases/0.157.0-linux/bin/codex",
                Some(codex_standalone_custom.as_str()),
            ),
            // Homebrew formula & cask (Apple Silicon + Intel)
            (
                "codex",
                "/usr/local/bin/codex",
                "/usr/local/Caskroom/codex/0.146.0/bin/codex",
                Some("/usr/local/bin/brew upgrade --cask codex"),
            ),
            (
                "claude",
                "/opt/homebrew/bin/claude",
                "/opt/homebrew/Caskroom/claude-code/2.1.274/claude",
                Some("/opt/homebrew/bin/brew upgrade --cask claude-code"),
            ),
            // Node managers: nvm / fnm / homebrew npm / volta
            (
                "codex",
                "/Users/me/.local/share/fnm_multishells/12345_abc/bin/codex",
                "/Users/me/.local/share/fnm_multishells/12345_abc/lib/node_modules/@openai/codex/bin/codex.js",
                Some("PATH='/Users/me/.local/share/fnm_multishells/12345_abc/bin':\"$PATH\" /Users/me/.local/share/fnm_multishells/12345_abc/bin/npm i -g @openai/codex@latest"),
            ),
            (
                "codex",
                "/Users/me/.volta/bin/codex",
                "/Users/me/.volta/tools/image/packages/codex/lib/node_modules/@openai/codex",
                Some("/Users/me/.volta/bin/volta install @openai/codex"),
            ),
            // Scoped postinstall settings for npm-managed Claude (managed + system prefix)
            (
                "claude",
                "/Users/me/.local/share/mise/installs/node/22/bin/claude",
                "/Users/me/.local/share/mise/installs/node/22/lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
                Some("npm_config_allow_scripts=@anthropic-ai/claude-code npm_config_ignore_scripts=false npm_config_include=optional /Users/me/.local/share/mise/installs/node/22/bin/claude update || PATH='/Users/me/.local/share/mise/installs/node/22/bin':\"$PATH\" /Users/me/.local/share/mise/installs/node/22/bin/npm i -g @anthropic-ai/claude-code@latest --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code"),
            ),
            (
                "claude",
                "/usr/local/bin/claude",
                "/usr/local/lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
                Some("npm_config_allow_scripts=@anthropic-ai/claude-code npm_config_ignore_scripts=false npm_config_include=optional /usr/local/bin/claude update"),
            ),
            // Spaced paths quoted across channels
            (
                "claude",
                "/Users/my name/.local/bin/claude",
                "/Users/my name/.local/share/claude/versions/2.1.146",
                Some("'/Users/my name/.local/bin/claude' update"),
            ),
            (
                "codex",
                "/opt/my brew/bin/codex",
                "/opt/my brew/Caskroom/codex/0.146.0/bin/codex",
                Some("'/opt/my brew/bin/brew' upgrade --cask codex"),
            ),
            (
                "codex",
                "/Users/my name/.nvm/versions/node/v22/bin/codex",
                "/Users/my name/.nvm/versions/node/v22/lib/node_modules/@openai/codex/bin/codex.js",
                Some("PATH='/Users/my name/.nvm/versions/node/v22/bin':\"$PATH\" '/Users/my name/.nvm/versions/node/v22/bin/npm' i -g @openai/codex@latest"),
            ),
        ];

        for &(tool, bin_path, real, expected) in cases {
            assert_eq!(
                anchored_command_from_paths(tool, bin_path, real).as_deref(),
                expected,
                "tool={tool} bin={bin_path} real={real}"
            );
        }
    }

    #[test]
    fn claude_updater_child_inherits_scoped_settings_without_parent_leakage() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        let temp = tempfile::tempdir().expect("temp dir should be created");
        let bin = temp.path().join("home dir/.nvm/versions/node/v22/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let claude = bin.join("claude");
        let npm = bin.join("npm");
        std::fs::write(
            &claude,
            "#!/bin/sh\n[ \"$1\" = update ] || exit 99\nnpm install -g @anthropic-ai/claude-code@latest\nexit \"$TEST_CLAUDE_EXIT\"\n",
        )
        .unwrap();
        std::fs::write(
            &npm,
            "#!/bin/sh\nprintf '%s|%s|%s|%s\n' \"\u{24}{npm_config_allow_scripts-unset}\" \"\u{24}{npm_config_ignore_scripts-unset}\" \"\u{24}{npm_config_include-unset}\" \"\u{24}*\"\n[ \"$1\" != i ] || exit \"$TEST_FALLBACK_EXIT\"\n",
        )
        .unwrap();
        for executable in [&claude, &npm] {
            std::fs::set_permissions(executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        let mut install = inst(&claude.to_string_lossy(), true);
        install.real = temp.path().join(
            "home dir/.nvm/versions/node/v22/lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
        );
        let command = installs_anchored_command("claude", &[install]).unwrap();
        let script = format!(
            "set -e\n{command}\nprintf 'after|%s|%s|%s\n' \"$npm_config_allow_scripts\" \"$npm_config_ignore_scripts\" \"$npm_config_include\""
        );
        let primary = "@anthropic-ai/claude-code|false|optional|install -g @anthropic-ai/claude-code@latest\n";
        let fallback = "previous-package|true|prod|i -g @anthropic-ai/claude-code@latest --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code\n";
        for (primary_exit, fallback_exit, expected_code, expected_output) in [
            (
                "0",
                "0",
                0,
                format!("{primary}after|previous-package|true|prod\n"),
            ),
            (
                "1",
                "0",
                0,
                format!("{primary}{fallback}after|previous-package|true|prod\n"),
            ),
            ("1", "42", 42, format!("{primary}{fallback}")),
        ] {
            let output = Command::new("/bin/bash")
                .args(["-c", &script])
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("npm_config_allow_scripts", "previous-package")
                .env("npm_config_ignore_scripts", "true")
                .env("npm_config_include", "prod")
                .env("TEST_CLAUDE_EXIT", primary_exit)
                .env("TEST_FALLBACK_EXIT", fallback_exit)
                .output()
                .expect("Claude update chain should start");
            assert_eq!(
                output.status.code(),
                Some(expected_code),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected_output);
        }
    }

    #[test]
    fn npm_anchor_supplies_sibling_node_to_env_shebang() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        let temp = tempfile::tempdir().expect("temp dir should be created");
        let bin = temp.path().join("home dir/.nvm/versions/node/v22.14.0/bin");
        std::fs::create_dir_all(&bin).expect("node bin should be created");

        let marker = temp.path().join("sibling-node-used");
        let node = bin.join("node");
        let npm = bin.join("npm");
        std::fs::write(
            &node,
            format!(
                "#!/bin/sh\nprintf sibling-node > {}\n",
                shell_single_quote(&marker.to_string_lossy())
            ),
        )
        .expect("fake node should be written");
        std::fs::write(&npm, "#!/usr/bin/env node\n").expect("fake npm should be written");
        for executable in [&node, &npm] {
            let mut permissions = std::fs::metadata(executable)
                .expect("fake executable metadata should exist")
                .permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(executable, permissions)
                .expect("fake executable should be executable");
        }

        let codex = bin.join("codex").to_string_lossy().into_owned();
        let real = temp
            .path()
            .join(
                "home dir/.nvm/versions/node/v22.14.0/lib/node_modules/@openai/codex/bin/codex.js",
            )
            .to_string_lossy()
            .into_owned();
        let command = anchored_command_from_paths("codex", &codex, &real)
            .expect("nvm codex should produce an anchored npm command");
        let output = Command::new("/bin/bash")
            .args(["-c", &command])
            .env("PATH", "/usr/bin:/bin")
            .output()
            .expect("anchored npm command should start");

        assert!(
            output.status.success(),
            "anchored npm command failed: {}",
            decode_command_output(&output.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(marker).expect("sibling node should leave a marker"),
            "sibling-node"
        );
    }

    #[test]
    fn brew_token_extraction() {
        assert_eq!(
            brew_formula_from_path("/opt/homebrew/Cellar/gemini-cli/0.13.0/bin/gemini").as_deref(),
            Some("gemini-cli")
        );
        assert_eq!(
            brew_formula_from_path("/opt/homebrew/lib/node_modules/openclaw/openclaw.mjs"),
            None
        );
        assert_eq!(
            brew_formula_from_path("/opt/homebrew/Caskroom/codex/0.146.0/bin/codex"),
            None
        );
        assert_eq!(
            brew_cask_from_path("/usr/local/Caskroom/codex/0.146.0/bin/codex").as_deref(),
            Some("codex")
        );
        assert_eq!(
            brew_cask_from_path("/opt/homebrew/Cellar/codex/1.2.3/bin/codex"),
            None
        );
    }

    #[test]
    fn default_install_selection() {
        assert_eq!(
            default_install(&[
                inst("/opt/homebrew/bin/openclaw", false),
                inst("/Users/me/.nvm/versions/node/v22/bin/openclaw", true),
            ])
            .map(|i| i.path.as_str()),
            Some("/Users/me/.nvm/versions/node/v22/bin/openclaw")
        );
        assert_eq!(
            default_install(&[inst("/opt/homebrew/bin/gemini", false)]).map(|i| i.path.as_str()),
            Some("/opt/homebrew/bin/gemini")
        );
        assert!(default_install(&[
            inst("/opt/homebrew/bin/openclaw", false),
            inst("/Users/me/.nvm/versions/node/v22/bin/openclaw", false),
        ])
        .is_none());
    }

    #[test]
    fn codex_broken_self_heal_gate() {
        let make = |path: &str, real: &str, runnable: bool, exited_with_error: bool| {
            let mut i = inst(path, true);
            i.real = PathBuf::from(real);
            i.runnable = runnable;
            i.exited_with_error = exited_with_error;
            i
        };

        // 真正报错退出的 nvm 安装触发 uninstall + install 自愈。
        let nvm_bin = "/Users/me/.nvm/versions/node/v22.14.0/bin/codex";
        let nvm_real =
            "/Users/me/.nvm/versions/node/v22.14.0/lib/node_modules/@openai/codex/bin/codex.js";
        assert_eq!(
            installs_anchored_command("codex", &[make(nvm_bin, nvm_real, false, true)]).as_deref(),
            Some("PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm uninstall -g @openai/codex || true; PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm i -g @openai/codex@latest")
        );

        // 探测超时（exited_with_error=false）与健康安装都只走普通 npm，不卸载旧版。
        let plain_npm = "PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm i -g @openai/codex@latest";
        for (runnable, exited_with_error) in [(false, false), (true, false)] {
            assert_eq!(
                installs_anchored_command(
                    "codex",
                    &[make(nvm_bin, nvm_real, runnable, exited_with_error)],
                )
                .as_deref(),
                Some(plain_npm)
            );
        }

        // 非 npm 来源（brew / volta / bun / standalone，即使装在 node 管理器 bin 目录下）
        // 损坏时必须交回各自渠道升级，绝不走 npm 重装。
        let standalone_real =
            "/Users/me/.codex/packages/standalone/releases/0.157.0-aarch64-apple-darwin/bin/codex";
        for (path, real, expected_exact, expected_suffix) in [
            (
                "/opt/homebrew/bin/codex",
                "/opt/homebrew/Cellar/codex/1.2.3/bin/codex",
                Some("/opt/homebrew/bin/brew upgrade codex"),
                None,
            ),
            (
                "/opt/homebrew/bin/codex",
                "/opt/homebrew/Caskroom/codex/0.146.0/bin/codex",
                Some("/opt/homebrew/bin/brew upgrade --cask codex"),
                None,
            ),
            (
                "/Users/me/.volta/bin/codex",
                "/Users/me/.volta/bin/codex",
                Some("/Users/me/.volta/bin/volta install @openai/codex"),
                None,
            ),
            (
                "/Users/me/.bun/bin/codex",
                "/Users/me/.bun/bin/codex",
                Some("/Users/me/.bun/bin/bun add -g @openai/codex@latest"),
                None,
            ),
            (
                "/Users/me/.local/bin/codex",
                standalone_real,
                None,
                Some(CODEX_INSTALL_UNIX),
            ),
            (
                "/opt/homebrew/bin/codex",
                standalone_real,
                None,
                Some(CODEX_INSTALL_UNIX),
            ),
            (
                "/Users/me/.nvm/versions/node/v22.19.0/bin/codex",
                standalone_real,
                None,
                Some(CODEX_INSTALL_UNIX),
            ),
        ] {
            let cmd = installs_anchored_command("codex", &[make(path, real, false, true)]).unwrap();
            assert!(!cmd.contains("npm"), "{path}: {cmd}");
            if let Some(exact) = expected_exact {
                assert_eq!(cmd, exact, "{path}");
            }
            if let Some(suffix) = expected_suffix {
                assert!(cmd.ends_with(suffix), "{path}: {cmd}");
            }
        }
    }

    #[test]
    fn shell_output_and_path_parsing() {
        assert_eq!(
            first_abs_path_line("🚀 Welcome back!\n/Users/me/.local/bin/claude\n"),
            Some("/Users/me/.local/bin/claude")
        );
        assert_eq!(first_abs_path_line("welcome\nbye\n"), None);

        // `.zshrc` 在标记之前打印了无关绝对路径（甚至另一个二进制路径）时不能截胡
        assert_eq!(
            command_v_abs_path_line(&format!(
                "/opt/homebrew/bin/pnpm\n{COMMAND_V_MARKER}\n/Users/me/Library/pnpm/bin/pi\n"
            )),
            Some("/Users/me/Library/pnpm/bin/pi")
        );
        // 工具是 shell 别名时，标记之后没有绝对路径，绝不能退回去捡标记前的路径
        assert_eq!(
            command_v_abs_path_line(&format!(
                "/opt/homebrew/bin/pnpm\n{COMMAND_V_MARKER}\nalias pi='pnpm install'\n"
            )),
            None
        );
        assert_eq!(
            command_v_abs_path_line("/Users/me/.local/bin/pi\n"),
            Some("/Users/me/.local/bin/pi")
        );

        assert_eq!(
            merge_path_segments(
                "/Users/me/.nvm/versions/node/v22/bin:/usr/bin:/bin",
                "/usr/bin:/bin:/usr/sbin"
            ),
            "/Users/me/.nvm/versions/node/v22/bin:/usr/bin:/bin:/usr/sbin"
        );
        assert_eq!(merge_path_segments("/usr/bin::/bin", ""), "/usr/bin:/bin");
    }

    #[test]
    fn agy_search_paths_include_desktop_app_bin() {
        // 只装了 Antigravity 桌面版时 agy 在 ~/.gemini/bin（#10105 / #10162）。
        let home = crate::config::get_home_dir();
        let paths = build_tool_search_paths("agy");
        assert!(paths.contains(&home.join(".gemini").join("bin")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_search_paths_include_pnpm_global_bin_dirs() {
        let home = crate::config::get_home_dir();
        let paths = build_tool_search_paths("claude");
        assert!(paths.contains(&home.join("Library/pnpm/bin")));
        assert!(paths.contains(&home.join("Library/pnpm")));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_search_paths_include_pnpm_global_bin_dirs() {
        let home = crate::config::get_home_dir();
        let paths = build_tool_search_paths("claude");
        assert!(paths.contains(&home.join(".local/share/pnpm/bin")));
        assert!(paths.contains(&home.join(".local/share/pnpm")));
    }

    #[cfg(unix)]
    #[test]
    fn locate_default_tool_preserves_multicall_symlink_launcher() {
        let dir = tempfile::tempdir().expect("temp dir should be created");
        let target = dir.path().join("store/pnpm");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "#!/bin/sh\n").unwrap();

        let launcher = dir.path().join("custom-bin/claude");
        std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, &launcher).unwrap();

        let real = std::fs::canonicalize(&launcher).unwrap();
        assert_ne!(launcher, real);

        // 原始入口不在 search_paths 里时，也必须返回未展开软链的 launcher，保留 argv[0]
        let resolved = locate_default_tool_in(
            "claude",
            Some(ResolvedPathDefault {
                launcher: launcher.clone(),
                real,
            }),
            &[],
            None,
        )
        .unwrap();
        assert_eq!(resolved, launcher);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn parse_login_shell_env_extracts_toolchain_vars_after_marker() {
        let raw = format!(
            "PATH=/stale/bin\nVP_HOME=/stale\n{LOGIN_ENV_MARKER}\
             PATH=/usr/bin\0VP_HOME=/Users/me/.vite-plus\0XDG_DATA_HOME=relative\0\
             OTHER=value\nVP_HOME=/wrong/home\0NPM_CONFIG_REGISTRY=https://example.org\0"
        );
        let parsed = parse_login_shell_env_output(&raw).unwrap();
        assert_eq!(parsed.path.as_deref(), Some("/usr/bin"));
        assert_eq!(
            parsed.vars,
            [("VP_HOME".to_owned(), "/Users/me/.vite-plus".to_owned())]
        );
        assert!(parse_login_shell_env_output("PATH=/stale/bin").is_none());
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn apply_login_shell_vars_fills_missing_without_clobbering_process_env() {
        let existing_home = std::env::var("HOME").expect("HOME should be set on Unix");
        let vars = vec![
            (
                "CC_SWITCH_TEST_LOGIN_ONLY_VAR".to_string(),
                "/Users/me/.vite-plus".to_string(),
            ),
            ("HOME".to_string(), "/should/not/override".to_string()),
        ];
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args([
            "-c",
            "printf '%s|%s' \"$CC_SWITCH_TEST_LOGIN_ONLY_VAR\" \"$HOME\"",
        ]);
        apply_login_shell_vars(&mut cmd, &vars);
        let out = cmd.output().expect("sh should run");
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            format!("/Users/me/.vite-plus|{existing_home}")
        );
    }

    #[test]
    fn is_conflicting_thresholds() {
        let make = |version: Option<&str>, runnable: bool| ToolInstallation {
            path: "/x".to_string(),
            version: version.map(str::to_string),
            runnable,
            error: None,
            exited_with_error: false,
            source: "nvm".to_string(),
            is_path_default: false,
            real: PathBuf::from("/x"),
        };
        assert!(!is_conflicting(&[make(Some("1.0.0"), true)]));
        assert!(!is_conflicting(&[
            make(Some("1.0.0"), true),
            make(Some("1.0.0"), true)
        ]));
        assert!(is_conflicting(&[
            make(Some("1.0.0"), true),
            make(Some("2.0.0"), true)
        ]));
        assert!(is_conflicting(&[
            make(Some("1.0.0"), true),
            make(Some("1.0.0"), false)
        ]));
    }
}

#[cfg(unix)]
#[test]
fn install_probe_base_path_and_non_utf8_preservation() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let inherited = std::ffi::OsString::from_vec(b"/usr/bin:/tmp/\xff/bin".to_vec());
    assert_eq!(
        prepend_search_dir_to_path(Path::new("/candidate/bin"), &inherited)
            .as_os_str()
            .as_bytes(),
        b"/candidate/bin:/usr/bin:/tmp/\xff/bin"
    );
    assert_eq!(
        install_probe_base_path(Some("/opt/homebrew/bin:/usr/bin"), &inherited)
            .as_os_str()
            .as_bytes(),
        b"/opt/homebrew/bin:/usr/bin:/usr/bin:/tmp/\xff/bin"
    );
    assert_eq!(install_probe_base_path(None, &inherited), inherited);
    assert_eq!(install_probe_base_path(Some(""), &inherited), inherited);
    assert_eq!(
        install_probe_base_path(Some("/login/bin"), std::ffi::OsStr::new("")),
        std::ffi::OsString::from("/login/bin")
    );
}

/// `#!/usr/bin/env node` 的启动器所在目录里没有 node、继承的 PATH 里也没有：只有补上登录
/// shell 的 PATH，`--version` 探测才跑得起来（#9810）。
#[cfg(unix)]
#[test]
fn install_probe_finds_interpreter_through_login_path() {
    use std::os::unix::fs::PermissionsExt;
    let write_exec = |path: &Path, body: &str| {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(path, body).expect("write script");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    };
    let interpreter = "cc-switch-test-fake-node-9810";
    let dir = tempfile::tempdir().expect("create temp dir");
    let node_bin = dir.path().join("node/bin");
    write_exec(
        &node_bin.join(interpreter),
        "#!/bin/sh\necho 'codex-cli 0.170.0'\n",
    );
    let npm_bin = dir.path().join("npm/bin");
    let launcher = npm_bin.join("codex");
    write_exec(&launcher, &format!("#!/usr/bin/env {interpreter}\n"));

    let inherited = std::ffi::OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin");
    let without_login =
        prepend_search_dir_to_path(&npm_bin, &install_probe_base_path(None, inherited));
    let out = run_probe_version_command(&launcher, &without_login).expect("spawn");
    assert!(!out.status.success());

    let login_path = node_bin.to_string_lossy().into_owned();
    let with_login = prepend_search_dir_to_path(
        &npm_bin,
        &install_probe_base_path(Some(&login_path), inherited),
    );
    let out = run_probe_version_command(&launcher, &with_login).expect("spawn");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "codex-cli 0.170.0"
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn mise_shim_target_resolves_shim_through_mise_which() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().expect("temp dir should be created");
    let root = temp.path();
    let node_bin = root.join("installs/node/22.12.0/bin");
    std::fs::create_dir_all(&node_bin).expect("node bin should be created");
    let target = node_bin.join("claude");
    std::fs::write(&target, "").expect("target should be written");

    let mise_dir = root.join("bin");
    std::fs::create_dir_all(&mise_dir).expect("mise dir should be created");
    let mise = mise_dir.join("mise");
    std::fs::write(
        &mise,
        format!(
            "#!/bin/sh\n[ \"$1\" = which ] && [ \"$2\" = claude ] && echo '{}'\n",
            target.display()
        ),
    )
    .expect("fake mise should be written");
    std::fs::set_permissions(&mise, std::fs::Permissions::from_mode(0o755))
        .expect("fake mise should be executable");

    let shims = root.join("shims");
    std::fs::create_dir_all(&shims).expect("shims dir should be created");
    let shim = shims.join("claude");
    std::os::unix::fs::symlink(&mise, &shim).expect("shim symlink should be created");
    let shim_real = std::fs::canonicalize(&shim).expect("shim should canonicalize");

    assert_eq!(
        mise_shim_target("claude", &shim, &shim_real, None),
        Some(target.clone())
    );
    let target_real = std::fs::canonicalize(&target).expect("target should canonicalize");
    assert_eq!(
        mise_shim_target("claude", &target, &target_real, None),
        None
    );
    assert_eq!(mise_shim_target("codex", &shim, &shim_real, None), None);

    // 枚举安装时 shim 换成真身，和 installs 目录那处去重成同一处（#9515）。
    let mut path_default = Some(shim_real.clone());
    let (path, real) = resolve_mise_shim_install(
        "claude",
        shim.clone(),
        shim_real.clone(),
        &mut path_default,
        None,
    );
    assert_eq!(path, target);
    assert_eq!(real, target_real);
    assert_eq!(path_default, Some(target_real));

    let mut path_default = Some(shim_real.clone());
    let (path, real) = resolve_mise_shim_install(
        "codex",
        shim.clone(),
        shim_real.clone(),
        &mut path_default,
        None,
    );
    assert_eq!(path, shim);
    assert_eq!(real, shim_real);
    assert_eq!(path_default, Some(shim_real));
}

#[test]
fn same_dir_cmd_is_shadowed_by_pathext_sibling() {
    assert!(!pathext_prefers_cmd_over_exe(None));
    assert!(!pathext_prefers_cmd_over_exe(Some(
        ".COM;.EXE;.BAT;.CMD;.VBS;.JS"
    )));
    assert!(pathext_prefers_cmd_over_exe(Some(".com;.cmd;.exe")));
    assert!(pathext_prefers_cmd_over_exe(Some(".COM;.CMD")));
    assert!(!pathext_prefers_cmd_over_exe(Some(".COM;.BAT")));

    let dir = tempfile::tempdir().expect("temp dir should be created");
    let cmd = dir.path().join("hermes.cmd");
    let exe = dir.path().join("hermes.exe");
    std::fs::write(&cmd, "").unwrap();

    let default_pathext = Some(".COM;.EXE;.BAT;.CMD");
    assert!(!shadowed_by_pathext_sibling(&cmd, default_pathext));

    std::fs::write(&exe, "").unwrap();
    assert!(shadowed_by_pathext_sibling(&cmd, default_pathext));
    assert!(!shadowed_by_pathext_sibling(&exe, default_pathext));

    let cmd_first = Some(".COM;.CMD;.EXE");
    assert!(!shadowed_by_pathext_sibling(&cmd, cmd_first));
    assert!(shadowed_by_pathext_sibling(&exe, cmd_first));

    let other = dir.path().join("codex.cmd");
    std::fs::write(&other, "").unwrap();
    assert!(!shadowed_by_pathext_sibling(&other, default_pathext));
}

#[test]
fn pathext_shadowing_sibling_names_the_launcher_that_runs_issue_9931() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let cmd = dir.path().join("hermes.cmd");
    let exe = dir.path().join("hermes.exe");
    std::fs::write(&cmd, "").expect("cmd launcher should be created");
    std::fs::write(&exe, "").expect("exe launcher should be created");

    // `where` lists hermes.cmd before hermes.exe, but the command line runs the
    // PATHEXT winner, so the PATH default must move to the .exe.
    let default_pathext = Some(".COM;.EXE;.BAT;.CMD;.VBS;.JS");
    assert_eq!(
        pathext_shadowing_sibling(&cmd, default_pathext),
        Some(exe.clone())
    );
    assert_eq!(pathext_shadowing_sibling(&exe, default_pathext), None);
    assert_eq!(pathext_shadowing_sibling(&cmd, None), Some(exe.clone()));

    let cmd_first = Some(".COM;.CMD;.EXE");
    assert_eq!(pathext_shadowing_sibling(&cmd, cmd_first), None);
    assert_eq!(
        pathext_shadowing_sibling(&exe, cmd_first),
        Some(cmd.clone())
    );

    // Without a sibling on disk nothing is shadowed.
    std::fs::remove_file(&exe).expect("exe launcher should be removed");
    assert_eq!(pathext_shadowing_sibling(&cmd, default_pathext), None);
}

#[cfg(target_os = "windows")]
#[test]
fn windows_path_default_prefers_pathext_winner_over_where_order_issue_9931() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let cmd = dir.path().join("hermes.cmd");
    let exe = dir.path().join("hermes.exe");
    std::fs::write(&cmd, "").expect("cmd launcher should be created");
    std::fs::write(&exe, "").expect("exe launcher should be created");

    let raw = format!("{}\r\n{}\r\n", cmd.display(), exe.display());
    assert_eq!(
        windows_preferred_path_default("hermes", &raw, Some(".COM;.EXE;.BAT;.CMD")),
        Some(exe)
    );
    assert_eq!(
        windows_preferred_path_default("hermes", &raw, Some(".COM;.CMD;.EXE")),
        Some(cmd)
    );
}

#[test]
fn foreign_shims_are_rejected() {
    assert!(is_vscode_copilot_shim(
        "copilot",
        Path::new(r"D:\Microsoft VS Code\bin\copilot-shim\copilot.exe")
    ));
    assert!(is_vscode_copilot_shim(
        "copilot",
        Path::new(r"C:\Program Files\Microsoft VS Code\bin\COPILOT-SHIM\copilot.cmd")
    ));
    assert!(!is_vscode_copilot_shim(
        "copilot",
        Path::new(r"C:\Users\me\AppData\Roaming\npm\copilot.cmd")
    ));
    assert!(!is_vscode_copilot_shim(
        "codex",
        Path::new(r"D:\x\copilot-shim\codex.exe")
    ));
}

/// Linux VS Code links `/usr/bin/copilot` to its `copilot-shim` placeholder, which exits
/// 127 with "GitHub Copilot CLI was not found"; it must read as not installed (#10228).
#[cfg(unix)]
#[test]
fn symlinked_vscode_copilot_shim_is_not_an_install() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("temp dir should be created");
    let shim = dir.path().join("share/code/bin/copilot-shim/copilot");
    std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
    std::fs::write(
        &shim,
        "#!/bin/sh\necho 'GitHub Copilot CLI was not found.'\nexit 127\n",
    )
    .unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(&shim, bin.join("copilot")).unwrap();

    assert!(tool_executable_candidates("copilot", &bin).is_empty());
    assert!(tool_executable_candidates("copilot", shim.parent().unwrap()).is_empty());
    assert!(matches!(
        scan_cli_version_in("copilot", std::slice::from_ref(&bin)),
        ShellProbe::NotFound(_)
    ));

    // A real CLI elsewhere is still found, and other tools are not affected.
    let real_bin = dir.path().join("npm/bin");
    std::fs::create_dir_all(&real_bin).unwrap();
    std::fs::write(real_bin.join("copilot"), "#!/bin/sh\necho 1.0.0\n").unwrap();
    std::fs::set_permissions(
        real_bin.join("copilot"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    assert_eq!(
        tool_executable_candidates("copilot", &real_bin),
        vec![real_bin.join("copilot")]
    );
    assert!(matches!(
        scan_cli_version_in("copilot", &[bin.clone(), real_bin]),
        ShellProbe::Found(version) if version == "1.0.0"
    ));
    assert_eq!(
        tool_executable_candidates("codex", &bin),
        vec![bin.join("codex")]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn cli_path_env_skips_windows_apps_alias_dir() {
    assert!(is_windows_app_execution_alias_dir(Path::new(
        r"C:\Users\tester\AppData\Local\Microsoft\WindowsApps"
    )));
    assert!(!is_windows_app_execution_alias_dir(Path::new(
        r"C:\Users\tester\AppData\Roaming\npm"
    )));
}

#[cfg(target_os = "windows")]
#[test]
fn expand_env_chars_resolves_nested_vars_and_guards_cycles() {
    assert_eq!(
        expand_env_chars(r"C:\Program Files\nodejs"),
        r"C:\Program Files\nodejs"
    );
    assert_eq!(expand_env_chars(r"C:\path\%%\tail"), r"C:\path\%%\tail");

    let process = |name: &str| match name.to_ascii_uppercase().as_str() {
        "USERPROFILE" => Some(r"C:\Users\tester".into()),
        "OVERRIDE" => Some(r"D:\runtime".into()),
        _ => None,
    };
    let registry = |name: &str| match name.to_ascii_uppercase().as_str() {
        "PNPM_HOME" => Some(r"%LOCALAPPDATA%\pnpm".into()),
        "LOCALAPPDATA" => Some(r"%USERPROFILE%\AppData\Local".into()),
        "OVERRIDE" => Some(r"D:\registry".into()),
        "CYCLE_A" => Some("%CYCLE_B%".into()),
        "CYCLE_B" => Some("%cycle_a%".into()),
        _ => None,
    };
    let expanded = expand_env_chars_with_lookup(
        r"%pnpm_home%;%OVERRIDE%;%MISSING%;%CYCLE_A%;%PNPM_HOME%;unfinished%",
        &process,
        &registry,
        &mut Vec::new(),
    );
    assert_eq!(
        expanded,
        r"C:\Users\tester\AppData\Local\pnpm;D:\runtime;%MISSING%;%cycle_a%;C:\Users\tester\AppData\Local\pnpm;unfinished%"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_path_lookup_ignores_same_named_file_in_current_directory() {
    let current_dir = tempfile::tempdir().expect("current directory should be created");
    let path_dir = tempfile::tempdir().expect("PATH directory should be created");
    std::fs::write(current_dir.path().join("codex.cmd"), "@echo current\r\n").unwrap();
    let expected = path_dir.path().join("codex.cmd");
    std::fs::write(&expected, "@echo path\r\n").unwrap();

    let effective_path = std::env::join_paths([path_dir.path()]).unwrap();
    let output = windows_path_lookup_command("codex", &effective_path)
        .current_dir(current_dir.path())
        .output()
        .expect("where.exe should execute");
    let stderr = decode_command_output(&output.stderr);
    let matches = decode_command_output(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect::<Vec<_>>();

    assert!(output.status.success(), "where.exe failed: {stderr}");
    assert_eq!(matches.len(), 1);
    assert_eq!(
        std::fs::canonicalize(&matches[0]).unwrap(),
        std::fs::canonicalize(&expected).unwrap()
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_executable_candidates_filter_foreign_and_shadowed_shims() {
    // Shadowed extensionless npm unix shim is skipped in favor of `.cmd`.
    let dir = tempfile::tempdir().unwrap();
    let extensionless = dir.path().join("codex");
    let cmd = dir.path().join("codex.cmd");
    std::fs::write(&extensionless, "").unwrap();
    std::fs::write(&cmd, "").unwrap();
    assert_eq!(
        tool_executable_candidates("codex", dir.path()),
        vec![cmd.clone(), dir.path().join("codex.exe")]
    );
    assert_eq!(
        windows_runnable_sibling_for_extensionless_tool(&extensionless).as_deref(),
        Some(cmd.as_path())
    );
}

#[cfg(target_os = "windows")]
#[test]
fn run_windows_tool_version_command_accepts_canonicalized_cmd_path() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = dir.path().join("codex.cmd");
    std::fs::write(&cmd, "@echo off\r\necho codex-cli 0.144.3\r\n").unwrap();
    let canonical = std::fs::canonicalize(&cmd).unwrap();
    assert!(canonical.to_string_lossy().starts_with(r"\\?\"));

    let current_path = std::env::var("PATH").unwrap_or_default();
    let output = run_windows_tool_version_command(&canonical, &current_path)
        .expect("canonicalized cmd shim should execute");
    assert!(
        output.status.success(),
        "cmd shim failed: {}",
        decode_command_output(&output.stderr)
    );
    assert_eq!(
        decode_command_output(&output.stdout).trim(),
        "codex-cli 0.144.3"
    );
}

#[test]
fn vscode_source_classification_and_copilot_shim_filtering() {
    assert_eq!(
        infer_install_source(Path::new(
            r"C:\Users\me\.vscode\extensions\anthropic.claude-code-2.1.346-win32-x64\resources\native-binary\claude.exe"
        )),
        "vscode"
    );
    assert_eq!(
        infer_install_source(Path::new(
            "/Users/me/.vscode-insiders/extensions/openai.chatgpt-26.1201.41126-darwin-arm64/bin/macos-aarch64/codex"
        )),
        "vscode"
    );
    assert_eq!(
        infer_install_source(Path::new(
            r"D:\Program Files (x86)\Microsoft VS Code\c1c08d4bc3\resources\app\node_modules.asar.unpacked\@microsoft\copilot-sdk-win32-x64\prebuilds\win32-x64\copilot-runtime.exe"
        )),
        "vscode"
    );
    assert_eq!(
        infer_install_source_for_install(
            Path::new("/usr/local/bin/claude"),
            Path::new(
                "/Users/me/.vscode/extensions/anthropic.claude-code-2.1.346-darwin-arm64/resources/native-binary/claude"
            ),
        ),
        "vscode"
    );

    // Both `bin/copilot-shim/` and `globalStorage/github.copilot-chat/copilotCli/` must be rejected.
    assert!(is_vscode_copilot_shim(
        "copilot",
        Path::new(
            r"C:\Users\me\AppData\Roaming\Code\User\globalStorage\github.copilot-chat\copilotCli\copilot.exe"
        )
    ));
    assert!(is_vscode_copilot_shim(
        "copilot",
        Path::new(
            "/Users/me/Library/Application Support/Code/User/globalStorage/github.copilot-chat/copilotCli/copilot"
        )
    ));
    assert!(!is_vscode_copilot_shim(
        "codex",
        Path::new(
            r"C:\Users\me\AppData\Roaming\Code\User\globalStorage\github.copilot-chat\copilotCli\codex.exe"
        )
    ));

    #[cfg(target_os = "windows")]
    {
        assert!(tool_executable_candidates(
            "copilot",
            Path::new(r"D:\Program Files (x86)\Microsoft VS Code\bin\copilot-shim")
        )
        .is_empty());
        assert!(tool_executable_candidates(
            "copilot",
            Path::new(
                r"C:\Users\me\AppData\Roaming\Code\User\globalStorage\github.copilot-chat\copilotCli"
            )
        )
        .is_empty());
    }
}

#[test]
fn vscode_default_install_priority_conflict_and_unmanaged_update_protection() {
    let make_install =
        |path: &str, version: &str, source: &str, is_path_default: bool| ToolInstallation {
            path: path.to_string(),
            version: Some(version.to_string()),
            runnable: true,
            error: None,
            exited_with_error: false,
            source: source.to_string(),
            is_path_default,
            real: PathBuf::from(path),
        };

    let vscode_claude_stable = || {
        make_install(
            r"C:\Users\me\.vscode\extensions\anthropic.claude-code-2.1.346-win32-x64\resources\native-binary\claude.exe",
            "2.1.346",
            "vscode",
            false,
        )
    };
    let vscode_claude_insiders = || {
        make_install(
            r"C:\Users\me\.vscode-insiders\extensions\anthropic.claude-code-2.1.340-win32-x64\resources\native-binary\claude.exe",
            "2.1.340",
            "vscode",
            false,
        )
    };
    let standalone_claude_a = || {
        make_install(
            r"C:\Users\me\AppData\Roaming\npm\claude.cmd",
            "2.1.300",
            "system",
            false,
        )
    };
    let standalone_claude_b = || {
        make_install(
            r"C:\Users\me\.volta\bin\claude.cmd",
            "2.1.310",
            "volta",
            false,
        )
    };

    // 1. Standalone (even non-PATH) takes precedence over VS Code.
    let mixed = vec![standalone_claude_a(), vscode_claude_stable()];
    assert_eq!(
        default_install(&mixed).map(|i| i.path.as_str()),
        Some(r"C:\Users\me\AppData\Roaming\npm\claude.cmd")
    );
    assert!(!is_conflicting(&mixed));
    let (mixed_cmd, mixed_confirm) = plan_command_for("claude", &mixed);
    assert!(!mixed_confirm);
    assert_ne!(mixed_cmd, UpdateCommand::Unmanaged);

    // 2. Two standalone + VS Code remains ambiguous and requires confirmation.
    let two_standalone = vec![
        standalone_claude_a(),
        standalone_claude_b(),
        vscode_claude_stable(),
    ];
    assert!(default_install(&two_standalone).is_none());
    assert!(is_conflicting(&two_standalone));
    let (_, two_confirm) = plan_command_for("claude", &two_standalone);
    assert!(two_confirm);

    // 3. Pure VS Code (single or Stable + Insiders) selects first VS Code install,
    // returns Unmanaged (NEVER `claude.exe update` or `npm i -g`), and does not false-conflict.
    let pure_vscode_cases: Vec<(&str, Vec<ToolInstallation>)> = vec![
        ("claude", vec![vscode_claude_stable()]),
        (
            "claude",
            vec![vscode_claude_stable(), vscode_claude_insiders()],
        ),
        (
            "codex",
            vec![make_install(
                r"C:\Users\me\.vscode\extensions\openai.chatgpt-26.1201.41126-win32-x64\bin\windows-x86_64\codex.exe",
                "0.174.0-alpha.17",
                "vscode",
                false,
            )],
        ),
        (
            "copilot",
            vec![make_install(
                r"D:\Program Files (x86)\Microsoft VS Code\c1c08d4bc3\resources\app\node_modules.asar.unpacked\@microsoft\copilot-sdk-win32-x64\prebuilds\win32-x64\copilot-runtime.exe",
                "1.0.122",
                "vscode",
                false,
            )],
        ),
    ];
    for (tool, installs) in pure_vscode_cases {
        assert_eq!(
            default_install(&installs).map(|i| i.source.as_str()),
            Some("vscode"),
            "{tool}"
        );
        assert!(
            installs_anchored_command(tool, &installs).is_none(),
            "{tool}"
        );
        assert_eq!(
            resolve_update_command(tool, &installs),
            UpdateCommand::Unmanaged,
            "{tool}"
        );
        assert!(!is_conflicting(&installs), "{tool}");
        let (cmd, confirm) = plan_command_for(tool, &installs);
        assert_eq!(cmd, UpdateCommand::Unmanaged, "{tool}");
        assert!(!confirm, "{tool}");
    }

    // 4. A VS Code install explicitly put on PATH competes with standalone installs.
    let mut vscode_on_path = vscode_claude_stable();
    vscode_on_path.is_path_default = true;
    let shadowed = vec![vscode_on_path, standalone_claude_a()];
    assert!(is_conflicting(&shadowed));
    let (shadowed_cmd, shadowed_confirm) = plan_command_for("claude", &shadowed);
    assert_eq!(shadowed_cmd, UpdateCommand::Unmanaged);
    assert!(shadowed_confirm);
}


#[test]
fn nvm_windows_proxy_resolves_to_its_single_install() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().canonicalize().expect("canonical tempdir");
    let shim = root.join(".shim");
    let version = root.join("installs").join("v26.13.1");
    std::fs::create_dir_all(&shim).expect("shim dir");
    std::fs::create_dir_all(&version).expect("version dir");
    std::fs::write(root.join("proxy.exe"), b"nvm proxy").expect("proxy");
    let proxy = shim.join("copilot.exe");
    std::fs::write(&proxy, b"nvm proxy").expect("proxy copy");
    let npm = tool_executable_candidates("copilot", &version).remove(0);
    std::fs::write(&npm, b"@echo off").expect("npm shim");
    let search_paths = vec![shim.clone(), version.clone()];

    // The only install belongs to a Node version that is not in use.
    assert_eq!(
        nvm_windows_proxy_target("copilot", &proxy, &proxy, std::slice::from_ref(&shim)),
        None
    );

    let mut path_default = Some(proxy.clone());
    let (path, real) = resolve_nvm_windows_proxy_install(
        "copilot",
        proxy.clone(),
        proxy.clone(),
        &search_paths,
        &mut path_default,
    );
    assert_eq!(path, npm);
    assert_eq!(real, npm);
    assert_eq!(path_default, Some(npm.clone()));

    // Another tool installed only in some other place keeps its proxy.
    assert_eq!(
        nvm_windows_proxy_target("codex", &proxy, &proxy, &search_paths),
        None
    );

    // Two Node versions with the tool: which one the proxy runs is unknown.
    let other = root.join("installs").join("v24.0.0");
    std::fs::create_dir_all(&other).expect("other version");
    let other_npm = tool_executable_candidates("copilot", &other).remove(0);
    std::fs::write(&other_npm, b"@echo off").expect("other npm shim");
    let mut path_default = Some(proxy.clone());
    let (path, _) = resolve_nvm_windows_proxy_install(
        "copilot",
        proxy.clone(),
        proxy.clone(),
        &search_paths,
        &mut path_default,
    );
    assert_eq!(path, proxy);
    assert_eq!(path_default, Some(proxy.clone()));
    std::fs::remove_file(&other_npm).expect("remove other npm shim");

    // A real binary that merely sits next to an nvm root is not a proxy.
    std::fs::write(&proxy, b"real copilot").expect("real binary");
    assert_eq!(
        nvm_windows_proxy_target("copilot", &proxy, &proxy, &search_paths),
        None
    );
    std::fs::write(&proxy, b"nvm proxy").expect("proxy copy");
    let launcher = shim.join("copilot.cmd");
    std::fs::write(&launcher, b"nvm proxy").expect("non-exe copy");
    assert_eq!(
        nvm_windows_proxy_target("copilot", &launcher, &launcher, &search_paths),
        None
    );
    assert_eq!(
        nvm_windows_proxy_target("copilot", &proxy, &proxy, &search_paths),
        Some(npm)
    );
}