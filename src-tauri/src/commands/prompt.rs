use crate::error::AppError;
use indexmap::IndexMap;
use std::path::PathBuf;
use std::str::FromStr;

use tauri::{AppHandle, State};

use crate::app_config::AppType;
use crate::prompt::Prompt;
use crate::services::prompt::PromptService;
use crate::store::AppState;

#[tauri::command]
pub async fn get_prompts(
    app: String,
    state: State<'_, AppState>,
) -> Result<IndexMap<String, Prompt>, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::get_prompts(&state, app_type)
}

#[tauri::command]
pub async fn upsert_prompt(
    app: String,
    id: String,
    prompt: Prompt,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::upsert_prompt(&state, app_type, &id, prompt)
}

#[tauri::command]
pub async fn delete_prompt(
    app: String,
    id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::delete_prompt(&state, app_type, &id)
}

#[tauri::command]
pub async fn enable_prompt(
    app: String,
    id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::enable_prompt(&state, app_type, &id)
}

#[tauri::command]
pub async fn import_prompt_from_file(
    app: String,
    state: State<'_, AppState>,
) -> Result<String, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::import_from_file(&state, app_type)
}

#[tauri::command]
pub async fn get_current_prompt_file_content(app: String) -> Result<Option<String>, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::get_current_file_content(app_type)
}

/// 提示词目标文件的位置：`path` 是完整路径（复制用），`displayPath` 把主目录写成 `~`（显示用）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptFileLocation {
    pub path: String,
    pub display_path: String,
}

#[tauri::command]
pub async fn get_prompt_file_location(app: String) -> Result<PromptFileLocation, String> {
    let app_type = AppType::from_str(&app)?;
    let path = crate::prompt_files::prompt_file_path(&app_type)?;
    Ok(PromptFileLocation {
        path: path.to_string_lossy().to_string(),
        display_path: crate::prompt_files::display_path(&path),
    })
}

/// 在系统文件管理器里打开应用提示词文件所在的目录（不存在就先建）。
#[tauri::command]
pub async fn open_prompt_folder(handle: AppHandle, app: String) -> Result<bool, String> {
    let app_type = AppType::from_str(&app)?;
    let prompt_dir = prepare_prompt_folder(&app_type)?;

    crate::host_open::open_path(&handle, &prompt_dir)
        .map_err(|e| format!("打开文件夹失败: {e}"))?;

    Ok(true)
}

fn prepare_prompt_folder(app_type: &AppType) -> Result<PathBuf, String> {
    let prompt_dir = crate::prompt_files::prompt_dir(app_type)?;

    if !prompt_dir.is_dir() {
        std::fs::create_dir_all(&prompt_dir).map_err(|e| format!("创建目录失败: {e}"))?;
    }

    Ok(prompt_dir)
}
