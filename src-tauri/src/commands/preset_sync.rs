//! 预设清单热更新命令。
//!
//! 读取缓存的磁盘 I/O 走阻塞线程池，避免占用 Tauri 命令线程；刷新命令本身是异步
//! 网络请求，失败时把可读原因原样交给前端。

use crate::services::preset_sync::{
    self, PresetRefreshResult, PresetSyncStatus, RemotePresetsPayload,
};

#[tauri::command]
pub async fn get_cached_remote_presets() -> Result<RemotePresetsPayload, String> {
    tauri::async_runtime::spawn_blocking(preset_sync::get_cached_remote_presets)
        .await
        .map_err(|error| format!("读取预设缓存任务失败: {error}"))
}

#[tauri::command]
pub async fn refresh_remote_presets(app: tauri::AppHandle) -> Result<PresetRefreshResult, String> {
    preset_sync::refresh_remote_presets(Some(&app)).await
}

#[tauri::command]
pub async fn get_preset_sync_status() -> Result<PresetSyncStatus, String> {
    tauri::async_runtime::spawn_blocking(preset_sync::get_preset_sync_status)
        .await
        .map_err(|error| format!("读取预设同步状态任务失败: {error}"))
}
