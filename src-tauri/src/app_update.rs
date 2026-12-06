//! 应用更新模块：仅以本仓库 GitHub Releases 为唯一更新源。
//!
//! - 检查更新：请求 `https://api.github.com/repos/dooooraemon/cc-switch-mine/releases/latest`
//!   并与当前版本做语义化版本比对；仓库尚未发布 Release（404）时视为已是最新。
//! - 后台自动下载：开关开启时后台下载对应 Windows MSI 安装包并校验 `SHA256SUMS.txt`（若存在），
//!   缓存在进程内存中，等待用户确认安装。
//! - 安装并重启：Windows 上执行退出前清理并启动 `msiexec /i <msi> /passive REBOOT=ReallySuppress AUTOLAUNCHAPP=True`。

use crate::sync_utils::MutexExt;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering as CmpOrdering;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// 本项目 GitHub Releases（唯一更新源）。
pub const RELEASES_PAGE_URL: &str = "https://github.com/dooooraemon/cc-switch-mine/releases";
pub const LATEST_RELEASE_PAGE_URL: &str =
    "https://github.com/dooooraemon/cc-switch-mine/releases/latest";
const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/dooooraemon/cc-switch-mine/releases/latest";

/// 待安装的版本变了就发给前端：载荷是 `Option<ReadyUpdate>`，`null` 表示缓存作废了
/// （版本被撤回），提示要收起。
pub const UPDATE_READY_EVENT: &str = "app-update-ready";

/// 手动安装或后台自动下载更新包时推送的进度事件。
pub const UPDATE_DOWNLOAD_PROGRESS_EVENT: &str = "update-download-progress";

/// 下载进度事件的最小推送间隔；首包与到达 100% 的末包不受限制。
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(100);

/// 启动后第一次检查的延迟：避开启动时的接管、导入等重活。
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(60);
/// 常驻托盘时定期检查更新的间隔。
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// 检查更新默认超时时间。
const DEFAULT_CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// 下载安装包超时时间。
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub available_version: String,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub release_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub sha256_url: Option<String>,
}

struct PendingUpdate {
    info: AppUpdateInfo,
    bytes: Vec<u8>,
}

static PENDING: Mutex<Option<PendingUpdate>> = Mutex::new(None);
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
/// 弹窗、关于页、托盘三个入口共用：同一时间只能有一次安装（安装会替换应用、做退出清理）。
static INSTALLING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReadyUpdate {
    pub version: String,
    pub notes: Option<String>,
}

/// 更新包下载进度（`downloaded` / `total` 单位为字节）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadProgress {
    pub version: String,
    pub downloaded: u64,
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoUpdateStatus {
    /// 这台机器能不能自动安装（仅 Windows 非便携版支持 MSI 自动安装）。
    pub supported: bool,
    /// 自动下载开关（设备级）。前端查到新版本时据此立刻触发下载，不用等后台循环。
    pub enabled: bool,
    pub downloading: bool,
    /// 已下载、待安装的版本。开关关着时不报（关掉即视为不要了）。
    pub ready: Option<ReadyUpdate>,
    /// 有应用在用路由服务：重启会切断进行中的请求，安装提示里要写明。
    pub routing_in_use: bool,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GitHubReleaseAsset>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
struct GitHubReleaseAsset {
    name: String,
    browser_download_url: String,
}

/// 便携版：可执行文件旁边有 `portable.ini`。便携版没有安装器，只能去下载页手动换。
pub fn is_portable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("portable.ini").is_file()))
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn platform_supports_self_install() -> bool {
    true
}

#[cfg(not(target_os = "windows"))]
fn platform_supports_self_install() -> bool {
    false
}

pub fn auto_install_supported() -> bool {
    !is_portable() && platform_supports_self_install()
}

fn enabled() -> bool {
    crate::settings::get_settings().auto_update_enabled
}

fn pending_guard() -> std::sync::MutexGuard<'static, Option<PendingUpdate>> {
    PENDING.lock_recover()
}

/// 已下载、待安装的版本；开关关着时视为没有。
pub fn ready() -> Option<ReadyUpdate> {
    if !enabled() {
        return None;
    }
    pending_guard().as_ref().map(|pending| ReadyUpdate {
        version: pending.info.available_version.clone(),
        notes: pending.info.notes.clone(),
    })
}

pub fn status(routing_in_use: bool) -> AutoUpdateStatus {
    AutoUpdateStatus {
        supported: auto_install_supported(),
        enabled: enabled(),
        downloading: DOWNLOADING.load(Ordering::SeqCst),
        ready: ready(),
        routing_in_use,
    }
}

/// 缓存里这个版本的安装包（复制一份）。不从缓存取走：安装失败时还能再装，离线也能重试；
/// 安装成功进程就退出了，缓存不用清。
pub fn pending_bytes_for(version: &str) -> Option<Vec<u8>> {
    pending_guard()
        .as_ref()
        .filter(|pending| pending.info.available_version == version)
        .map(|pending| pending.bytes.clone())
}

/// 离线时的退路：检查不了更新，就装已经下好的那个版本（同样只复制、不取走）。
pub fn any_pending() -> Option<(AppUpdateInfo, Vec<u8>)> {
    pending_guard()
        .as_ref()
        .map(|pending| (pending.info.clone(), pending.bytes.clone()))
}

/// 缓存作废（服务器上已经没有这个版本了）：清掉，并让前端提示和托盘入口一起收起。
pub fn discard_pending(app: &AppHandle) {
    if pending_guard().take().is_some() {
        log::info!("已下载的应用更新不再可用，已丢弃");
        let _ = app.emit(UPDATE_READY_EVENT, None::<ReadyUpdate>);
        crate::tray::refresh_tray_menu(app);
    }
}

/// 生成下载进度回调：约每 100ms 最多推送一次，避免大文件高频 chunk 刷屏 IPC；
/// 首包与到达总大小（100%）时立即推送，保证进度条起得来、最终能走到 100%。
pub fn emit_download_progress_callback(
    app: AppHandle,
    version: String,
) -> impl FnMut(u64, Option<u64>) {
    let mut state = ProgressEmitter::new(version, move |progress| {
        // 窗口关闭 / 应用退出时事件发不出去，忽略即可，不影响下载本身。
        let _ = app.emit(UPDATE_DOWNLOAD_PROGRESS_EVENT, progress);
    });
    move |downloaded, total| state.on_progress(downloaded, total)
}

/// 进度回调的节流状态（与具体事件发送解耦，便于单元测试）。
struct ProgressEmitter<F: FnMut(UpdateDownloadProgress)> {
    version: String,
    emit: F,
    last_emit_at: Option<Instant>,
    last_downloaded: u64,
}

impl<F: FnMut(UpdateDownloadProgress)> ProgressEmitter<F> {
    fn new(version: String, emit: F) -> Self {
        Self {
            version,
            emit,
            last_emit_at: None,
            last_downloaded: 0,
        }
    }

    fn on_progress(&mut self, downloaded: u64, total: Option<u64>) {
        // 同一次下载里进度只会前进；收到乱序/回退的值直接忽略。
        if downloaded < self.last_downloaded {
            return;
        }
        self.last_downloaded = downloaded;

        let first = self.last_emit_at.is_none();
        let finished = total.is_some_and(|total| total > 0 && downloaded >= total);
        let due = self
            .last_emit_at
            .is_some_and(|at| at.elapsed() >= PROGRESS_EMIT_INTERVAL);
        if !first && !finished && !due {
            return;
        }

        self.last_emit_at = Some(Instant::now());
        (self.emit)(UpdateDownloadProgress {
            version: self.version.clone(),
            downloaded,
            total,
        });
    }
}

/// 安装期间持有；安装失败返回时随 drop 释放，成功时进程直接退出 / 重启。
pub struct InstallGuard;

impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

pub fn is_installing() -> bool {
    INSTALLING.load(Ordering::SeqCst)
}

/// 拿到安装权；已经有一次安装在跑就返回 `None`。
pub fn begin_install() -> Option<InstallGuard> {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        None
    } else {
        Some(InstallGuard)
    }
}

fn user_agent() -> String {
    format!("CC-Switch-Mine/{}", env!("CARGO_PKG_VERSION"))
}

fn normalize_version(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['v', 'V'])
        .split('+')
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn parse_version_parts(version: &str) -> Option<(Vec<u64>, Option<String>)> {
    let normalized = normalize_version(version);
    if normalized.is_empty() {
        return None;
    }
    let (core, pre) = match normalized.split_once('-') {
        Some((c, p)) => (c, Some(p.to_string())),
        None => (normalized.as_str(), None),
    };
    let nums: Option<Vec<u64>> = core.split('.').map(|s| s.parse::<u64>().ok()).collect();
    let nums = nums?;
    if nums.is_empty() {
        return None;
    }
    Some((nums, pre))
}

fn compare_prerelease(a: &str, b: &str) -> CmpOrdering {
    let a_parts: Vec<&str> = a.split('.').collect();
    let b_parts: Vec<&str> = b.split('.').collect();
    let max_len = a_parts.len().max(b_parts.len());

    for idx in 0..max_len {
        match (a_parts.get(idx), b_parts.get(idx)) {
            (None, Some(_)) => return CmpOrdering::Less,
            (Some(_), None) => return CmpOrdering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(nx), Ok(ny)) => nx.cmp(&ny),
                    (Ok(_), Err(_)) => CmpOrdering::Less,
                    (Err(_), Ok(_)) => CmpOrdering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ord != CmpOrdering::Equal {
                    return ord;
                }
            }
            (None, None) => break,
        }
    }
    CmpOrdering::Equal
}

/// 语义化版本比较：当 `candidate > current` 时返回 `true`。
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some((cur_nums, cur_pre)), Some((cand_nums, cand_pre))) =
        (parse_version_parts(current), parse_version_parts(candidate))
    else {
        return false;
    };

    let max_len = cur_nums.len().max(cand_nums.len());
    for idx in 0..max_len {
        let a = *cur_nums.get(idx).unwrap_or(&0);
        let b = *cand_nums.get(idx).unwrap_or(&0);
        match b.cmp(&a) {
            CmpOrdering::Greater => return true,
            CmpOrdering::Less => return false,
            CmpOrdering::Equal => continue,
        }
    }

    match (cur_pre.as_deref(), cand_pre.as_deref()) {
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => false,
        (Some(a), Some(b)) => compare_prerelease(b, a) == CmpOrdering::Greater,
    }
}

fn select_windows_msi_asset(
    assets: &[GitHubReleaseAsset],
    is_arm64: bool,
) -> Option<&GitHubReleaseAsset> {
    let msi_assets: Vec<&GitHubReleaseAsset> = assets
        .iter()
        .filter(|asset| asset.name.to_ascii_lowercase().ends_with(".msi"))
        .collect();
    if msi_assets.is_empty() {
        return None;
    }

    if is_arm64 {
        msi_assets
            .iter()
            .copied()
            .find(|asset| asset.name.to_ascii_lowercase().contains("arm64"))
            .or_else(|| msi_assets.first().copied())
    } else {
        msi_assets
            .iter()
            .copied()
            .find(|asset| {
                let lower = asset.name.to_ascii_lowercase();
                !lower.contains("arm64") && !lower.contains("aarch64")
            })
            .or_else(|| msi_assets.first().copied())
    }
}

fn select_sha256_asset(assets: &[GitHubReleaseAsset]) -> Option<&GitHubReleaseAsset> {
    assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
}

fn parse_sha256_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim();
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let rest = parts.collect::<Vec<_>>().join(" ");
        let file = rest.trim_start_matches('*').trim();
        let basename = file.rsplit(['/', '\\']).next().unwrap_or(file);
        if hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
            && basename.eq_ignore_ascii_case(target)
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// 从本项目 GitHub Releases 检查最新版本，并与 `current_version` 比对。
pub async fn check_latest_release_for_version(
    current_version: &str,
    timeout_ms: Option<u64>,
) -> Result<Option<AppUpdateInfo>, String> {
    let client = crate::proxy::http_client::get();
    let timeout = timeout_ms
        .filter(|ms| *ms > 0)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_CHECK_TIMEOUT);

    let response = client
        .get(LATEST_RELEASE_API_URL)
        .header(reqwest::header::USER_AGENT, user_agent())
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(timeout)
        .send()
        .await
        .map_err(|e| format!("检查更新失败: {e}"))?;

    if response.status() == reqwest::StatusCode::NOT_FOUND {
        // 仓库尚未发布任何 Release，视为已是最新，不报错
        return Ok(None);
    }

    if !response.status().is_success() {
        return Err(format!(
            "检查更新失败: GitHub Releases 返回 HTTP {}",
            response.status().as_u16()
        ));
    }

    let release: GitHubRelease = response
        .json()
        .await
        .map_err(|e| format!("解析 GitHub Release 信息失败: {e}"))?;

    if release.draft {
        return Ok(None);
    }

    let available_version = normalize_version(&release.tag_name);
    if available_version.is_empty() || !is_newer_version(current_version, &available_version) {
        return Ok(None);
    }

    let msi_asset = select_windows_msi_asset(&release.assets, cfg!(target_arch = "aarch64"));
    let sha256_asset = select_sha256_asset(&release.assets);
    let release_url = if release.html_url.trim().is_empty() {
        format!("{RELEASES_PAGE_URL}/tag/v{available_version}")
    } else {
        release.html_url
    };

    Ok(Some(AppUpdateInfo {
        current_version: normalize_version(current_version),
        available_version,
        notes: release.body.filter(|s| !s.trim().is_empty()),
        pub_date: release.published_at,
        release_url,
        download_url: msi_asset.map(|a| a.browser_download_url.clone()),
        asset_name: msi_asset.map(|a| a.name.clone()),
        sha256_url: sha256_asset.map(|a| a.browser_download_url.clone()),
    }))
}

/// 从本项目 GitHub Releases 检查是否有比当前运行版本更新的版本。
pub async fn check_latest_release(timeout_ms: Option<u64>) -> Result<Option<AppUpdateInfo>, String> {
    check_latest_release_for_version(env!("CARGO_PKG_VERSION"), timeout_ms).await
}

/// 下载指定 Release 的 Windows MSI 安装包，并在 Release 附带 `SHA256SUMS.txt` 时校验哈希。
pub async fn download_release_bytes<F>(
    info: &AppUpdateInfo,
    mut on_chunk: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(u64, Option<u64>),
{
    let Some(download_url) = info.download_url.as_deref() else {
        return Err(
            "当前 Release 未包含 Windows MSI 安装包，请前往 Releases 页面手动下载".to_string(),
        );
    };

    let client = crate::proxy::http_client::get();
    let response = client
        .get(download_url)
        .header(reqwest::header::USER_AGENT, user_agent())
        .timeout(DOWNLOAD_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("下载更新失败: {e}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "下载更新失败: HTTP {}",
            response.status().as_u16()
        ));
    }

    let total = response.content_length();
    let mut bytes = Vec::with_capacity(total.unwrap_or(0) as usize);
    let mut downloaded: u64 = 0;
    let mut stream = response.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("读取更新安装包数据失败: {e}"))?;
        bytes.extend_from_slice(&chunk);
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        on_chunk(downloaded, total);
    }

    if bytes.is_empty() {
        return Err("下载更新失败: 安装包为空".to_string());
    }

    if let (Some(sha256_url), Some(asset_name)) =
        (info.sha256_url.as_deref(), info.asset_name.as_deref())
    {
        match client
            .get(sha256_url)
            .header(reqwest::header::USER_AGENT, user_agent())
            .timeout(DEFAULT_CHECK_TIMEOUT)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(text) = resp.text().await {
                    if let Some(expected) = parse_sha256_for_asset(&text, asset_name) {
                        let actual = sha256_hex(&bytes);
                        if actual != expected {
                            return Err(format!(
                                "更新包 SHA-256 校验失败（期望 {expected}，实际 {actual}）"
                            ));
                        }
                        log::info!("更新包 SHA-256 校验通过: {asset_name}");
                    }
                }
            }
            Ok(resp) => {
                log::warn!(
                    "获取 SHA256SUMS.txt 失败（HTTP {}），跳过校验",
                    resp.status().as_u16()
                );
            }
            Err(e) => {
                log::warn!("获取 SHA256SUMS.txt 失败（{e}），跳过校验");
            }
        }
    }

    Ok(bytes)
}

#[cfg(target_os = "windows")]
fn write_installer_temp_file(
    info: &AppUpdateInfo,
    bytes: &[u8],
) -> Result<std::path::PathBuf, String> {
    let safe_version: String = info
        .available_version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let filename = format!("CC-Switch-Mine-update-v{safe_version}.msi");
    let path = std::env::temp_dir().join(filename);
    std::fs::write(&path, bytes).map_err(|e| format!("写入更新安装包失败: {e}"))?;
    Ok(path)
}

/// 执行更新安装并重启应用（Windows 使用 MSI 静默/进度条安装并自动重启）。
pub async fn install_and_restart(
    app: AppHandle,
    info: AppUpdateInfo,
    bytes: Vec<u8>,
) -> Result<bool, String> {
    log::info!("开始安装应用更新: {}", info.available_version);

    #[cfg(target_os = "windows")]
    {
        let msi_path = write_installer_temp_file(&info, &bytes)?;

        // Windows 安装器运行前先执行退出清理并移除托盘图标，避免残留死图标或占用文件。
        crate::save_window_state_before_exit(&app);
        crate::cleanup_before_exit(&app).await;
        crate::remove_tray_icon_before_exit(&app);
        crate::destroy_single_instance_lock(&app);
        tokio::time::sleep(Duration::from_millis(100)).await;

        let mut cmd = std::process::Command::new("msiexec.exe");
        cmd.arg("/i")
            .arg(&msi_path)
            .arg("/passive")
            .arg("REBOOT=ReallySuppress")
            .arg("AUTOLAUNCHAPP=True");
        cmd.spawn().map_err(|e| {
            format!(
                "Windows 更新安装失败: {e}。已执行退出前清理，代理或 Live 接管可能已暂停；请重启应用或重新开启代理后再试。"
            )
        })?;

        std::process::exit(0);
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, bytes);
        Err(format!(
            "当前平台不支持自动安装 MSI，请前往 Releases 页面下载：{}",
            info.release_url
        ))
    }
}

struct DownloadingFlag;

impl Drop for DownloadingFlag {
    fn drop(&mut self) {
        DOWNLOADING.store(false, Ordering::SeqCst);
    }
}

/// 检查并下载最新版本，放进缓存，然后通知前端和托盘。已经下好同一版本就直接返回。
/// 同时只跑一份：正在下载时再调用，返回当前缓存（可能为空）。
pub async fn download_latest(app: &AppHandle) -> Result<Option<ReadyUpdate>, String> {
    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        return Ok(ready());
    }
    let _flag = DownloadingFlag;

    let Some(info) = check_latest_release(None).await? else {
        // 已是最新（或缓存的版本被撤回了）：缓存的包不能再装。
        discard_pending(app);
        return Ok(None);
    };

    if info.download_url.is_none() {
        return Ok(None);
    }

    let cached_same_version = pending_guard()
        .as_ref()
        .is_some_and(|pending| pending.info.available_version == info.available_version);
    if cached_same_version {
        return Ok(ready());
    }

    log::info!("后台下载应用更新: {}", info.available_version);
    let progress_version = info.available_version.clone();
    let progress = emit_download_progress_callback(app.clone(), progress_version);
    let bytes = download_release_bytes(&info, progress).await?;
    log::info!(
        "应用更新已下载，等待用户确认安装: {}",
        info.available_version
    );

    let ready_update = ReadyUpdate {
        version: info.available_version.clone(),
        notes: info.notes.clone(),
    };
    *pending_guard() = Some(PendingUpdate { info, bytes });

    let _ = app.emit(UPDATE_READY_EVENT, Some(&ready_update));
    crate::tray::refresh_tray_menu(app);
    Ok(Some(ready_update))
}

/// 开关打开时，启动一分钟后检查一次，之后每 6 小时一次。
pub fn spawn_background_loop(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            if enabled() && auto_install_supported() {
                if let Err(e) = download_latest(&app).await {
                    log::warn!("自动更新下载失败: {e}");
                }
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_install_runs_at_a_time_and_failure_releases_it() {
        let first = begin_install().expect("first install gets the slot");
        assert!(is_installing());
        assert!(begin_install().is_none(), "second entry point is refused");
        assert!(is_installing());
        assert!(
            begin_install().is_none(),
            "third entry point is refused too"
        );
        drop(first);
        assert!(!is_installing());
        let again = begin_install();
        assert!(again.is_some());
    }

    #[test]
    fn version_comparison_handles_semver_and_prerelease() {
        assert!(is_newer_version("4.0.49", "4.0.50"));
        assert!(is_newer_version("4.0.49", "v4.1.0"));
        assert!(is_newer_version("v4.0.49-beta.1", "4.0.49"));
        assert!(is_newer_version("4.0.49-beta.1", "4.0.49-beta.2"));
        assert!(!is_newer_version("4.0.50", "4.0.50"));
        assert!(!is_newer_version("4.0.50", "4.0.49"));
        assert!(!is_newer_version("4.0.50", "4.0.50-beta.1"));
        assert!(!is_newer_version("4.0.50", "invalid"));
    }

    #[test]
    fn selects_matching_windows_msi_asset() {
        let assets = vec![
            GitHubReleaseAsset {
                name: "SHA256SUMS.txt".to_string(),
                browser_download_url: "https://example.com/SHA256SUMS.txt".to_string(),
            },
            GitHubReleaseAsset {
                name: "CC-Switch-Mine-v4.0.50-Windows-arm64.msi".to_string(),
                browser_download_url: "https://example.com/arm64.msi".to_string(),
            },
            GitHubReleaseAsset {
                name: "CC-Switch-Mine-v4.0.50-Windows.msi".to_string(),
                browser_download_url: "https://example.com/x64.msi".to_string(),
            },
        ];

        assert_eq!(
            select_windows_msi_asset(&assets, false).map(|a| a.name.as_str()),
            Some("CC-Switch-Mine-v4.0.50-Windows.msi")
        );
        assert_eq!(
            select_windows_msi_asset(&assets, true).map(|a| a.name.as_str()),
            Some("CC-Switch-Mine-v4.0.50-Windows-arm64.msi")
        );
        assert_eq!(
            select_sha256_asset(&assets).map(|a| a.name.as_str()),
            Some("SHA256SUMS.txt")
        );
    }

    #[test]
    fn parses_sha256sums_file() {
        let content = "\
7ce013c8f8e76f94c2cdf6637eec5bf58f571179fdd2d520b6a5d691dff65f58  CC-Switch-Mine-v4.0.49-Windows.msi
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *other.msi
";
        assert_eq!(
            parse_sha256_for_asset(content, "CC-Switch-Mine-v4.0.49-Windows.msi").as_deref(),
            Some("7ce013c8f8e76f94c2cdf6637eec5bf58f571179fdd2d520b6a5d691dff65f58")
        );
        assert_eq!(
            parse_sha256_for_asset(content, "other.msi").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert!(parse_sha256_for_asset(content, "missing.msi").is_none());
    }

    #[test]
    fn download_progress_callback_emits_first_throttles_middle_and_always_finishes() {
        let emitted = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = emitted.clone();
        let mut callback = ProgressEmitter::new("4.0.54".to_string(), move |progress| {
            sink.borrow_mut().push(progress);
        });

        // 首包立即推送（即使与下一包间隔不到 100ms）
        callback.on_progress(1024, Some(4096));
        assert_eq!(emitted.borrow().len(), 1);
        assert_eq!(
            emitted.borrow()[0],
            UpdateDownloadProgress {
                version: "4.0.54".to_string(),
                downloaded: 1024,
                total: Some(4096),
            }
        );

        // 首包之后的中间包：不到 100ms 节流，不推送
        callback.on_progress(2048, Some(4096));
        callback.on_progress(3072, Some(4096));
        assert_eq!(emitted.borrow().len(), 1);

        // 到达总大小（100%）时必须立即推送，不能被节流吞掉
        callback.on_progress(4096, Some(4096));
        assert_eq!(emitted.borrow().len(), 2);
        assert_eq!(emitted.borrow()[1].downloaded, 4096);
        assert_eq!(emitted.borrow()[1].total, Some(4096));
    }

    #[test]
    fn download_progress_callback_emits_periodically_when_not_final() {
        let emitted = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = emitted.clone();
        let mut callback = ProgressEmitter::new("4.0.54".to_string(), move |progress| {
            sink.borrow_mut().push(progress);
        });

        callback.on_progress(1024, Some(8192));
        assert_eq!(emitted.borrow().len(), 1);
        std::thread::sleep(PROGRESS_EMIT_INTERVAL + Duration::from_millis(20));
        callback.on_progress(2048, Some(8192));
        assert_eq!(emitted.borrow().len(), 2);

        // total 为空时（上游无 Content-Length）也能按节流周期上报已下载大小
        callback.on_progress(4096, None);
        assert_eq!(emitted.borrow().len(), 2);
        std::thread::sleep(PROGRESS_EMIT_INTERVAL + Duration::from_millis(20));
        callback.on_progress(8192, None);
        assert_eq!(emitted.borrow().len(), 3);
        assert_eq!(emitted.borrow()[2].total, None);
    }

    #[tokio::test]
    #[ignore = "hits live GitHub Releases API for dooooraemon/cc-switch-mine"]
    async fn live_github_releases_check_and_download() {
        let current = env!("CARGO_PKG_VERSION");

        // 同版本应返回 None（已是最新）
        let same = check_latest_release_for_version(current, Some(30_000))
            .await
            .expect("live check for current version should succeed");
        assert!(same.is_none(), "current version {current} should be up-to-date, got {same:?}");

        // 低版本应检测到最新 Release 并成功下载 + 校验 SHA-256
        let info = check_latest_release_for_version("4.0.49", Some(30_000))
            .await
            .expect("live check for older version should succeed")
            .expect("older version should detect published latest release");
        assert_eq!(info.available_version, current);
        assert!(info.release_url.starts_with(RELEASES_PAGE_URL));
        assert!(info.download_url.is_some(), "latest release should contain a Windows MSI asset");
        assert!(info.sha256_url.is_some(), "latest release should contain SHA256SUMS.txt");

        let mut last_downloaded = 0u64;
        let bytes = download_release_bytes(&info, |downloaded, _| {
            last_downloaded = downloaded;
        })
        .await
        .expect("live MSI download and SHA-256 verification should succeed");
        assert!(!bytes.is_empty());
        assert_eq!(last_downloaded, bytes.len() as u64);
    }
}