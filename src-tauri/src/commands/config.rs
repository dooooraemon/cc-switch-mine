use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

use crate::app_config::AppType;
use crate::codex_config;
use crate::config;

use std::str::FromStr;

#[tauri::command]
pub async fn get_agy_desktop_status() -> Result<crate::agy_config::AgyDesktopStatus, String> {
    tokio::task::spawn_blocking(crate::agy_config::desktop_status)
        .await
        .map_err(|e| format!("检测 Antigravity 桌面应用失败: {e}"))
}

#[tauri::command]
pub async fn get_config_dir(app: String) -> Result<String, String> {
    Ok(app_config_dir(&app)?.to_string_lossy().to_string())
}

/// 每个应用的配置目录：设置页显示的路径和「打开文件夹」打开的是同一个。
fn app_config_dir(app: &str) -> Result<std::path::PathBuf, String> {
    let dir = match AppType::from_str(app)? {
        AppType::Claude => config::get_claude_config_dir(),
        AppType::ClaudeDesktop => crate::claude_desktop_config::get_config_library_path()?,
        AppType::Codex => codex_config::get_codex_config_dir(),
        AppType::Agy => crate::agy_config::effective_config_dir(),
        AppType::Copilot => crate::copilot_config::copilot_dir(),
    };

    Ok(dir)
}

#[tauri::command]
pub async fn open_config_folder(handle: AppHandle, app: String) -> Result<bool, String> {
    let config_dir = app_config_dir(&app)?;

    if !config_dir.exists() {
        std::fs::create_dir_all(&config_dir).map_err(|e| format!("创建目录失败: {e}"))?;
    }

    crate::host_open::open_path(&handle, &config_dir)
        .map_err(|e| format!("打开文件夹失败: {e}"))?;

    Ok(true)
}

#[tauri::command]
pub async fn pick_directory(
    app: AppHandle,
    #[allow(non_snake_case)] defaultPath: Option<String>,
) -> Result<Option<String>, String> {
    let initial = defaultPath
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());

    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut builder = app.dialog().file();
        if let Some(path) = initial {
            builder = builder.set_directory(path);
        }
        builder.blocking_pick_folder()
    })
    .await
    .map_err(|e| format!("弹出目录选择器失败: {e}"))?;

    match result {
        Some(file_path) => {
            let resolved = file_path
                .simplified()
                .into_path()
                .map_err(|e| format!("解析选择的目录失败: {e}"))?;
            Ok(Some(resolved.to_string_lossy().to_string()))
        }
        None => Ok(None),
    }
}

#[tauri::command]
pub async fn open_app_config_folder(handle: AppHandle) -> Result<bool, String> {
    let config_dir = config::get_app_config_dir();

    if !config_dir.exists() {
        std::fs::create_dir_all(&config_dir).map_err(|e| format!("创建目录失败: {e}"))?;
    }

    crate::host_open::open_path(&handle, &config_dir)
        .map_err(|e| format!("打开文件夹失败: {e}"))?;

    Ok(true)
}

/// 在文件管理器中定位应用诊断日志 cc-switch.log；文件还没生成时打开日志目录
#[tauri::command]
pub async fn reveal_app_log_file() -> Result<bool, String> {
    let log_dir = crate::panic_hook::get_log_dir();
    let log_file = log_dir.join("cc-switch.log");

    let target = if log_file.exists() {
        log_file
    } else {
        std::fs::create_dir_all(&log_dir).map_err(|e| format!("创建目录失败: {e}"))?;
        log_dir
    };

    tauri_plugin_opener::reveal_item_in_dir(&target).map_err(|e| format!("打开文件夹失败: {e}"))?;

    Ok(true)
}
