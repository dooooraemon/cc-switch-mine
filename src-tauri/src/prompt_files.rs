use std::path::{Path, PathBuf};

use crate::app_config::AppType;
use crate::codex_config::get_codex_auth_path;
use crate::config::get_claude_settings_path;
use crate::error::AppError;

pub(crate) fn validate_prompt_content(_app: &AppType, _content: &str) -> Result<(), AppError> {
    Ok(())
}

/// 返回指定应用所使用的提示词文件路径。
pub fn prompt_file_path(app: &AppType) -> Result<PathBuf, AppError> {
    if matches!(app, AppType::ClaudeDesktop) {
        return Err(AppError::localized(
            "app.prompts_unsupported",
            "当前应用暂不支持 Prompts",
            "This app does not support Prompts",
        ));
    }

    let base_dir: PathBuf = match app {
        AppType::Claude => get_base_dir_with_fallback(get_claude_settings_path(), ".claude"),
        AppType::Codex => get_base_dir_with_fallback(get_codex_auth_path(), ".codex"),
        // agy 只从各「定制根目录」读独立的 AGENTS.md；全局那一个是 ~/.gemini/config，Key 模式的
        // 私有 --gemini_dir 也经软链共享它。别用 ~/.gemini/GEMINI.md：那是 Gemini CLI 的。
        AppType::Agy => crate::agy_config::customizations_dir(),
        // Copilot CLI 的个人指令是 `~/.copilot/copilot-instructions.md`（`copilot instruction list`）。
        AppType::Copilot => crate::copilot_config::copilot_dir(),
        AppType::ClaudeDesktop => unreachable!("handled above"),
    };

    let filename = match app {
        AppType::Claude => "CLAUDE.md",
        AppType::Codex => "AGENTS.md",
        AppType::Agy => "AGENTS.md",
        AppType::Copilot => "copilot-instructions.md",
        AppType::ClaudeDesktop => unreachable!("handled above"),
    };

    Ok(base_dir.join(filename))
}

/// 返回指定应用提示词文件所在的目录。
pub fn prompt_dir(app: &AppType) -> Result<PathBuf, AppError> {
    prompt_dir_from_path(&prompt_file_path(app)?)
}

fn prompt_dir_from_path(path: &Path) -> Result<PathBuf, AppError> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .ok_or_else(|| AppError::Message(format!("无法解析提示词目录: {}", path.display())))
}

/// 把用户主目录前缀换成 `~`，给界面显示用（复制路径仍用完整路径）。
pub fn display_path(path: &Path) -> String {
    display_path_with_home(path, &crate::config::get_home_dir())
}

fn display_path_with_home(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        Err(_) => path.display().to_string(),
    }
}

fn get_base_dir_with_fallback(primary_path: PathBuf, fallback_dir: &str) -> PathBuf {
    primary_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| crate::config::get_home_dir().join(fallback_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_path_shortens_the_home_prefix_only() {
        let home = Path::new("/Users/me");
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            display_path_with_home(&home.join(".claude").join("CLAUDE.md"), home),
            format!("~{sep}.claude{sep}CLAUDE.md")
        );
        assert_eq!(display_path_with_home(home, home), "~");
        assert_eq!(
            display_path_with_home(Path::new("/opt/claude/CLAUDE.md"), home),
            "/opt/claude/CLAUDE.md"
        );
        // 只认整段目录前缀，不把 /Users/meow 当成 /Users/me 下面
        assert_eq!(
            display_path_with_home(Path::new("/Users/meow/CLAUDE.md"), home),
            "/Users/meow/CLAUDE.md"
        );
    }

    #[test]
    fn agy_prompt_file_uses_agents_md() {
        let path = prompt_file_path(&AppType::Agy).expect("Agy prompt path");

        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("AGENTS.md")
        );
    }

    #[test]
    fn copilot_prompt_file_uses_copilot_instructions_md() {
        let path = prompt_file_path(&AppType::Copilot).expect("Copilot prompt path");

        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("copilot-instructions.md")
        );
    }

    #[test]
    fn get_base_dir_with_fallback_uses_parent_or_home_fallback() {
        let primary = Path::new("custom").join("settings.json");
        assert_eq!(
            get_base_dir_with_fallback(primary, ".claude"),
            PathBuf::from("custom")
        );
        assert_eq!(
            get_base_dir_with_fallback(PathBuf::new(), ".claude"),
            crate::config::get_home_dir().join(".claude")
        );
    }
}
