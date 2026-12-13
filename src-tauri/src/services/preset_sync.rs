//! 预设清单热更新服务。
//!
//! 从本仓库受控的 HTTPS 清单源拉取供应商预设增量清单（Claude Code / Codex /
//! Claude Desktop / Gemini），完成 ETag 条件请求、体积与 Schema/安全白名单校验、
//! 版本仲裁、原子磁盘缓存与后台静默同步。全流程只读写预设缓存并发送 HTTPS GET，
//! 不接触代理服务、数据库或各应用的 live 配置。
//!
//! 校验失败或网络异常时绝不覆盖磁盘上已有的有效缓存；读取缓存失败时静默降级为
//! 内置预设基线，保证应用启动与代理运行不受影响。

use crate::sync_utils::MutexExt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::Emitter;
use url::Url;

/// 当前客户端支持的清单 Schema 版本。
pub const SUPPORTED_PRESET_SCHEMA_VERSION: u32 = 1;
/// 与安装包一同编译的内置预设基线版本号。
pub const BUILTIN_PRESET_MANIFEST_VERSION: &str = "2026.12.13.1";
/// 默认远端预设清单源（本仓库 main 分支受控文件）。
pub const DEFAULT_PRESET_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/dooooraemon/cc-switch-mine/main/presets/manifest.json";
/// 有效预设清单发生变化时推送给前端的事件名。
pub const PRESETS_UPDATED_EVENT: &str = "presets-updated";

const PRESET_CACHE_FILE_NAME: &str = "presets-cache.json";
/// 响应体硬上限：流式接收与 gzip 解压后的体积都不超过 1 MiB。
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
/// 本地缓存读前文件大小硬上限：为格式化缩进与元字段留 4 倍余量，同时防止损坏的
/// 超大文件被整份读入内存。
const MAX_CACHE_FILE_BYTES: u64 = (MAX_MANIFEST_BYTES as u64) * 4;
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// 清单顶层允许的键；未来新增字段必须同步升级 `schemaVersion`。
const MANIFEST_TOP_LEVEL_KEYS: &[&str] = &[
    "schemaVersion",
    "manifestVersion",
    "minAppVersion",
    "updatedAt",
    "notes",
    "claude",
    "codex",
    "claudeDesktop",
    "gemini",
    "searchAliases",
    "sortWeights",
    "commonProbeModels",
];

/// 清单与 Codex 场景额外需要拦截的凭据承载键：请求头容器、身份令牌与 Codex
/// 身份字段。与仓库单一事实源
/// [`ProviderService::is_sensitive_config_key`](crate::services::provider::ProviderService::is_sensitive_config_key)
/// 一起组成 [`is_manifest_credential_key`]；匹配一律 ASCII 大小写不敏感。
///
/// 前端契约单测镜像本清单，调整时必须同步。
const MANIFEST_EXTRA_SENSITIVE_KEYS: &[&str] = &[
    "http_headers",
    "env_http_headers",
    "httpheaders",
    "envhttpheaders",
    "custom_headers",
    "customheaders",
    "accesstoken",
    "refreshtoken",
    "idtoken",
    "authtoken",
    "bearertoken",
    "sessiontoken",
    "agent_identity",
    "agentidentity",
];

/// 需要强制校验协议与主机名的 URL 字段。
const URL_KEYS: &[&str] = &["websiteUrl", "apiKeyUrl", "modelsUrl", "baseUrl", "baseURL"];

/// Codex `config` TOML 顶层允许出现的键，与前端 `presetPreferenceKeys.test.ts` 对齐。
const CODEX_ALLOWED_TOP_LEVEL_KEYS: &[&str] = &[
    "model_provider",
    "model",
    "model_reasoning_effort",
    "review_model",
    "model_verbosity",
    "model_context_window",
    "model_auto_compact_token_limit",
    "model_providers",
];

/// `[model_providers.*]` 子表允许出现的键：与 `deeplink::codex_link::TABLE_KEYS`
/// 的不可信配置白名单对齐，并剔除凭据/请求头承载键 `experimental_bearer_token`、
/// `http_headers`。未列出的键（含 `auth`、`aws`、`gateway_oauth`、`env_key`、
/// `env_key_instructions`、`env_http_headers` 及未来新增键，无论值是否为空）一律
/// 整份拒绝，避免远端预设让 Codex 执行命令、读取本机云凭据、从环境变量取 Key
/// 或注入请求头鉴权。顺序与 `TABLE_KEYS` 保持一致，前端契约单测镜像本清单。
const CODEX_ALLOWED_PROVIDER_KEYS: &[&str] = &[
    "name",
    "base_url",
    "wire_api",
    "requires_openai_auth",
    "model_catalog_url",
    "capabilities",
    "query_params",
    "request_max_retries",
    "stream_max_retries",
    "stream_idle_timeout_ms",
    "websocket_connect_timeout_ms",
    "supports_websockets",
    "supports_standalone_web_search",
];

/// 清单版本仲裁结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestArbitration {
    /// 远端清单版本高于内置基线，作为活跃覆盖生效。
    Active,
    /// 远端清单版本不高于内置基线，丢弃其覆盖内容、回退内置基线。
    Outdated,
    /// Schema 版本或最低应用版本不兼容，忽略该清单。
    Incompatible,
}

/// 磁盘缓存结构。只有通过校验且版本高于内置基线的清单才会写入 `manifest`。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PresetCacheFile {
    #[serde(default)]
    etag: Option<String>,
    /// 上次写入有效远端清单的时间（毫秒时间戳）。
    #[serde(default)]
    fetched_at: Option<i64>,
    /// 上次 200 检查的落盘时间（毫秒时间戳）；命中 304 时只刷新内存态，
    /// 不改写本字段。
    #[serde(default)]
    last_checked_at: Option<i64>,
    #[serde(default)]
    source_url: String,
    #[serde(default)]
    manifest: Option<Value>,
}

/// 前端读取缓存与热更新事件共用的有效预设载荷。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePresetsPayload {
    pub manifest: Option<Value>,
    pub effective_version: String,
    pub builtin_version: String,
    /// `"remote"`（远端增量生效）或 `"builtin"`（内置基线）。
    pub source: String,
    pub source_url: String,
    pub fetched_at: Option<i64>,
    pub last_checked_at: Option<i64>,
    pub notes: Option<String>,
}

/// 手动刷新结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetRefreshResult {
    /// 有效清单内容或来源发生变化（含远端升级与远端回退至内置基线）。
    pub updated: bool,
    /// 命中 HTTP 304。
    pub not_modified: bool,
    pub payload: RemotePresetsPayload,
}

/// 设置页展示的同步状态。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetSyncStatus {
    pub enabled: bool,
    pub effective_version: String,
    pub builtin_version: String,
    pub source: String,
    pub source_url: String,
    pub fetched_at: Option<i64>,
    pub last_checked_at: Option<i64>,
    pub notes: Option<String>,
    pub last_error: Option<String>,
}

static PRESET_CACHE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static REFRESH_IN_FLIGHT: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
/// 最近一次同步失败原因，仅保存在内存态；任何一次成功检查后清空。
static LAST_SYNC_ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();
/// 内存态的上次成功检查时间：命中 304 时不写磁盘，仅在此刷新（毫秒时间戳）。
static LAST_CHECKED_AT: OnceLock<Mutex<Option<i64>>> = OnceLock::new();

fn cache_lock() -> &'static Mutex<()> {
    PRESET_CACHE_LOCK.get_or_init(|| Mutex::new(()))
}

fn refresh_lock() -> &'static tokio::sync::Mutex<()> {
    REFRESH_IN_FLIGHT.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn sync_error_slot() -> &'static Mutex<Option<String>> {
    LAST_SYNC_ERROR.get_or_init(|| Mutex::new(None))
}

fn set_last_error(error: Option<String>) {
    *sync_error_slot().lock_recover() = error;
}

fn last_error() -> Option<String> {
    sync_error_slot().lock_recover().clone()
}

fn checked_at_slot() -> &'static Mutex<Option<i64>> {
    LAST_CHECKED_AT.get_or_init(|| Mutex::new(None))
}

/// 记录一次成功检查时间；内存态保持单调，不因时钟回拨而倒退。
fn record_last_checked_at(timestamp: i64) {
    let mut slot = checked_at_slot().lock_recover();
    *slot = Some(slot.map_or(timestamp, |previous| previous.max(timestamp)));
}

fn runtime_last_checked_at() -> Option<i64> {
    *checked_at_slot().lock_recover()
}

/// 磁盘缓存检查时间与内存态检查时间取较大值：304 不落盘也能立即反映本次检查。
fn merged_last_checked_at(disk: Option<i64>) -> Option<i64> {
    match (disk, runtime_last_checked_at()) {
        (Some(disk), Some(runtime)) => Some(disk.max(runtime)),
        (disk, None) => disk,
        (None, runtime) => runtime,
    }
}

#[cfg(test)]
fn reset_runtime_state() {
    set_last_error(None);
    *checked_at_slot().lock_recover() = None;
}

fn now_millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn default_cache() -> PresetCacheFile {
    PresetCacheFile {
        source_url: DEFAULT_PRESET_MANIFEST_URL.to_string(),
        ..PresetCacheFile::default()
    }
}

fn cache_path() -> PathBuf {
    crate::config::get_app_config_dir().join(PRESET_CACHE_FILE_NAME)
}

fn read_cache_unlocked() -> PresetCacheFile {
    let path = cache_path();
    match fs::metadata(&path) {
        Ok(metadata) if metadata.len() > MAX_CACHE_FILE_BYTES => {
            log::warn!(
                "预设缓存文件超过 {} 字节上限，已降级到内置基线: {}",
                MAX_CACHE_FILE_BYTES,
                path.display()
            );
            return default_cache();
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return default_cache(),
        Err(error) => {
            log::warn!(
                "读取预设缓存元数据失败，按内置基线处理: {}: {error}",
                path.display()
            );
            return default_cache();
        }
    }
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return default_cache(),
        Err(error) => {
            log::warn!(
                "读取预设缓存失败，按内置基线处理: {}: {error}",
                path.display()
            );
            return default_cache();
        }
    };
    match serde_json::from_slice::<PresetCacheFile>(&bytes) {
        Ok(mut cache) => {
            if cache.source_url.trim().is_empty() {
                cache.source_url = DEFAULT_PRESET_MANIFEST_URL.to_string();
            }
            cache
        }
        Err(error) => {
            log::warn!(
                "预设缓存文件损坏，已降级到内置基线: {}: {error}",
                path.display()
            );
            default_cache()
        }
    }
}

fn read_cache() -> PresetCacheFile {
    let _guard = cache_lock().lock_recover();
    read_cache_unlocked()
}

fn write_cache_unlocked(cache: &PresetCacheFile) -> Result<(), String> {
    // 紧凑序列化（无缩进）：本地缓存读侧有 `MAX_CACHE_FILE_BYTES` 硬上限，不能
    // 沿用会随层级膨胀体积的格式化序列化。
    let bytes =
        serde_json::to_vec(cache).map_err(|error| format!("序列化预设缓存失败: {error}"))?;
    // 写前校验：超限直接拒写，绝不触碰磁盘上可能仍然有效的旧缓存。
    if bytes.len() as u64 > MAX_CACHE_FILE_BYTES {
        return Err(format!(
            "预设缓存序列化后为 {} 字节，超过 {} 字节上限，拒绝写入并保留旧缓存",
            bytes.len(),
            MAX_CACHE_FILE_BYTES
        ));
    }
    let path = cache_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建预设缓存目录失败: {}: {error}", parent.display()))?;
    }
    crate::config::atomic_write(&path, &bytes).map_err(|error| format!("写入预设缓存失败: {error}"))
}

/// 仅测试用于在临时数据目录预置缓存；生产异步链路只走 [`write_cache_async`]。
#[cfg(test)]
fn write_cache(cache: &PresetCacheFile) -> Result<(), String> {
    let _guard = cache_lock().lock_recover();
    write_cache_unlocked(cache)
}

/// 异步链路读取缓存：阻塞磁盘 I/O 交给 `spawn_blocking`，标准 `Mutex` 只在
/// 阻塞线程内短暂持有，绝不跨 `.await`。
async fn read_cache_async() -> Result<PresetCacheFile, String> {
    tokio::task::spawn_blocking(|| {
        let _guard = cache_lock().lock_recover();
        read_cache_unlocked()
    })
    .await
    .map_err(|error| format!("读取预设缓存任务失败: {error}"))
}

/// 异步链路写入缓存，语义同 [`read_cache_async`]。
async fn write_cache_async(cache: PresetCacheFile) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let _guard = cache_lock().lock_recover();
        write_cache_unlocked(&cache)
    })
    .await
    .map_err(|error| format!("写入预设缓存任务失败: {error}"))?
}

/// 校验缓存中的清单并按版本仲裁保留或丢弃，异常与不兼容情形记日志后回退内置基线。
fn sanitize_cached_manifest(cache: &mut PresetCacheFile) {
    let Some(manifest) = cache.manifest.take() else {
        return;
    };
    match validate_manifest_for_app(
        &manifest,
        env!("CARGO_PKG_VERSION"),
        BUILTIN_PRESET_MANIFEST_VERSION,
    ) {
        Ok(ManifestArbitration::Active) => {
            cache.manifest = Some(manifest);
        }
        // 内置基线已是最新：丢弃过期覆盖，但保留 etag 供下次条件请求。
        Ok(ManifestArbitration::Outdated) => {}
        Ok(ManifestArbitration::Incompatible) => {
            log::warn!("预设缓存与当前应用版本不兼容，已回退内置基线");
            cache.etag = None;
        }
        Err(error) => {
            log::warn!("预设缓存清单校验失败，已回退内置基线: {error}");
            cache.etag = None;
        }
    }
}

fn build_payload(cache: &PresetCacheFile) -> RemotePresetsPayload {
    let source_url = match cache.source_url.trim() {
        "" => DEFAULT_PRESET_MANIFEST_URL,
        url => url,
    };
    match cache.manifest.as_ref() {
        Some(manifest) => RemotePresetsPayload {
            manifest: cache.manifest.clone(),
            effective_version: manifest
                .get("manifestVersion")
                .and_then(Value::as_str)
                .unwrap_or(BUILTIN_PRESET_MANIFEST_VERSION)
                .to_string(),
            builtin_version: BUILTIN_PRESET_MANIFEST_VERSION.to_string(),
            source: "remote".to_string(),
            source_url: source_url.to_string(),
            fetched_at: cache.fetched_at,
            last_checked_at: merged_last_checked_at(cache.last_checked_at),
            notes: manifest
                .get("notes")
                .and_then(Value::as_str)
                .map(str::to_string),
        },
        None => RemotePresetsPayload {
            manifest: None,
            effective_version: BUILTIN_PRESET_MANIFEST_VERSION.to_string(),
            builtin_version: BUILTIN_PRESET_MANIFEST_VERSION.to_string(),
            source: "builtin".to_string(),
            source_url: source_url.to_string(),
            fetched_at: cache.fetched_at,
            last_checked_at: merged_last_checked_at(cache.last_checked_at),
            notes: None,
        },
    }
}

fn effective_content_changed(before: &RemotePresetsPayload, after: &RemotePresetsPayload) -> bool {
    before.source != after.source
        || before.effective_version != after.effective_version
        || before.manifest != after.manifest
}

/// 解析点分数字版本（每段无符号整数）。
fn parse_dot_version(version: &str) -> Option<Vec<u64>> {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed
        .split('.')
        .map(|segment| {
            if segment.is_empty() || !segment.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            segment.parse::<u64>().ok()
        })
        .collect()
}

/// 按数值逐段比较点分版本，避免字典序 `"10" < "2"` 的缺陷；缺段按 0 处理。
pub(crate) fn compare_dot_version(left: &str, right: &str) -> Option<Ordering> {
    let left = parse_dot_version(left)?;
    let right = parse_dot_version(right)?;
    let segments = left.len().max(right.len());
    for index in 0..segments {
        let left = left.get(index).copied().unwrap_or(0);
        let right = right.get(index).copied().unwrap_or(0);
        match left.cmp(&right) {
            Ordering::Equal => {}
            ordering => return Some(ordering),
        }
    }
    Some(Ordering::Equal)
}

/// 解析语义化版本：数字核心段 + 可选预发布标识。
fn parse_semver(version: &str) -> Option<(Vec<u64>, Option<String>)> {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_build = trimmed
        .split_once('+')
        .map_or(trimmed, |(core, _build)| core);
    let (core, pre_release) = match without_build.split_once('-') {
        Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_string())),
        Some(_) => return None,
        None => (without_build, None),
    };
    let numbers = parse_dot_version(core)?;
    if numbers.is_empty() {
        return None;
    }
    Some((numbers, pre_release))
}

/// 比较语义化版本；当前应用版本与 `minAppVersion` 都只使用数字核心，预发布标识按
/// 常见 semver 规则（无预发布 > 有预发布）兜底。
pub(crate) fn compare_semver(left: &str, right: &str) -> Option<Ordering> {
    let (left_numbers, left_pre) = parse_semver(left)?;
    let (right_numbers, right_pre) = parse_semver(right)?;
    let segments = left_numbers.len().max(right_numbers.len());
    for index in 0..segments {
        let left = left_numbers.get(index).copied().unwrap_or(0);
        let right = right_numbers.get(index).copied().unwrap_or(0);
        match left.cmp(&right) {
            Ordering::Equal => {}
            ordering => return Some(ordering),
        }
    }
    match (left_pre, right_pre) {
        (None, None) => Some(Ordering::Equal),
        (None, Some(_)) => Some(Ordering::Greater),
        (Some(_), None) => Some(Ordering::Less),
        (Some(left), Some(right)) => {
            let left_parts: Vec<&str> = left.split('.').collect();
            let right_parts: Vec<&str> = right.split('.').collect();
            for index in 0..left_parts.len().max(right_parts.len()) {
                match (left_parts.get(index), right_parts.get(index)) {
                    (None, None) => break,
                    (None, Some(_)) => return Some(Ordering::Less),
                    (Some(_), None) => return Some(Ordering::Greater),
                    (Some(left), Some(right)) => {
                        let left_number = left.parse::<u64>().ok();
                        let right_number = right.parse::<u64>().ok();
                        let ordering = match (left_number, right_number) {
                            (Some(left), Some(right)) => left.cmp(&right),
                            (Some(_), None) => Ordering::Less,
                            (None, Some(_)) => Ordering::Greater,
                            (None, None) => left.cmp(right),
                        };
                        if ordering != Ordering::Equal {
                            return Some(ordering);
                        }
                    }
                }
            }
            Some(Ordering::Equal)
        }
    }
}

/// URL 校验：仅允许 `http://` / `https://` 且必须有主机名；允许 `${...}` 占位符模板，
/// 但拒绝控制字符与空白字符。
fn validate_http_url(label: &str, url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Ok(());
    }
    if url
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(format!("{label} 包含不允许的空格或控制字符: {url}"));
    }
    let rest = url
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("http://"))
        .map(|_| &url[7..])
        .or_else(|| {
            url.get(..8)
                .filter(|prefix| prefix.eq_ignore_ascii_case("https://"))
                .map(|_| &url[8..])
        })
        .ok_or_else(|| format!("{label} 仅允许 http:// 或 https:// 协议: {url}"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or_default()
    };
    if host.trim().is_empty() {
        return Err(format!("{label} 缺少主机名: {url}"));
    }
    Ok(())
}

/// 校验 `url` 与其同项基准地址严格同源（协议、主机、端口一致）。
///
/// 模型列表等地址会携带用户凭据发起请求，跨源即等同于把凭据发往第三方域名。
/// 基准地址缺失、为空或任一地址无法解析时均整份拒绝，与 Codex
/// `model_catalog_url` / `deeplink::codex_link::check_catalog_origin` 同一口径。
fn validate_same_origin_url(
    label: &str,
    url: &str,
    base_label: &str,
    base_url: Option<&str>,
) -> Result<(), String> {
    validate_http_url(label, url)?;
    let base = base_url
        .filter(|base| !base.trim().is_empty())
        .ok_or_else(|| format!("{label} 必须与 {base_label} 同源，但 {base_label} 缺失或为空"))?;
    let parsed_url = Url::parse(url)
        .map_err(|error| format!("{label} 不是合法的绝对 URL，无法校验同源: {url}: {error}"))?;
    let parsed_base = Url::parse(base).map_err(|error| {
        format!("{base_label} 不是合法的绝对 URL，无法校验同源: {base}: {error}")
    })?;
    if parsed_url.origin() != parsed_base.origin() {
        return Err(format!(
            "{label} 必须与 {base_label} 同源（协议、主机、端口一致）: {url} vs {base}"
        ));
    }
    Ok(())
}

/// 递归校验清单中所有 URL 字段与 `endpointCandidates[]`。
fn validate_url_fields(value: &Value, path: &str) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let child_path = format!("{path}.{key}");
                if URL_KEYS.contains(&key.as_str()) {
                    match child {
                        Value::Null => {}
                        Value::String(url) => validate_http_url(&child_path, url)?,
                        _ => return Err(format!("{child_path} 必须是字符串")),
                    }
                } else if key == "endpointCandidates" {
                    let candidates = child
                        .as_array()
                        .ok_or_else(|| format!("{child_path} 必须是字符串数组"))?;
                    for (index, candidate) in candidates.iter().enumerate() {
                        let candidate = candidate
                            .as_str()
                            .ok_or_else(|| format!("{child_path}[{index}] 必须是字符串"))?;
                        validate_http_url(&format!("{child_path}[{index}]"), candidate)?;
                    }
                }
                validate_url_fields(child, &child_path)?;
            }
            Ok(())
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                validate_url_fields(item, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// 判断清单任意层级的键是否为凭据/机密承载键。
///
/// 首选复用仓库单一事实源
/// [`ProviderService::is_sensitive_config_key`](crate::services::provider::ProviderService::is_sensitive_config_key)，
/// 自动覆盖大小写归一后的 `*_KEY` / `*_API_KEY` / `*_ACCESS_KEY*` / `*_TOKEN`
/// / `*_CUSTOM_HEADERS` / `CREDENTIAL` / `SECRET` / `PASSWORD` /
/// `BEARER_TOKEN` / `COOKIE` / `AUTHORIZATION` 等整类命名；再补充清单与 Codex
/// 特有的驼峰、请求头容器与身份令牌键。
fn is_manifest_credential_key(key: &str) -> bool {
    crate::services::provider::ProviderService::is_sensitive_config_key(key)
        || MANIFEST_EXTRA_SENSITIVE_KEYS
            .iter()
            .any(|candidate| key.eq_ignore_ascii_case(candidate))
}

/// 递归扫描整棵 JSON 树：禁止脚本字段；凭据字段只允许缺失、`null` 或空字符串。
fn scan_forbidden_fields(value: &Value, path: &str) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let child_path = format!("{path}.{key}");
                if key.eq_ignore_ascii_case("usage_script")
                    || key.eq_ignore_ascii_case("usageScript")
                {
                    return Err(format!("预设清单包含禁止的脚本字段: {child_path}"));
                }
                if is_manifest_credential_key(key) {
                    match child {
                        Value::Null => {}
                        Value::String(secret) if secret.is_empty() => {}
                        _ => {
                            return Err(format!("预设清单包含非空凭据字段: {child_path}"));
                        }
                    }
                }
                scan_forbidden_fields(child, &child_path)?;
            }
            Ok(())
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                scan_forbidden_fields(item, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_optional_maps(manifest: &Map<String, Value>) -> Result<(), String> {
    if let Some(updated_at) = manifest.get("updatedAt") {
        if !updated_at.is_string() {
            return Err("updatedAt 必须是字符串".to_string());
        }
    }
    if let Some(notes) = manifest.get("notes") {
        if !notes.is_string() {
            return Err("notes 必须是字符串".to_string());
        }
    }
    if let Some(aliases) = manifest.get("searchAliases") {
        let aliases = aliases
            .as_object()
            .ok_or_else(|| "searchAliases 必须是 JSON 对象".to_string())?;
        for (key, value) in aliases {
            if key.trim().is_empty() {
                return Err("searchAliases 不允许空键".to_string());
            }
            if !value.is_string() {
                return Err(format!("searchAliases.{key} 必须是字符串"));
            }
        }
    }
    if let Some(weights) = manifest.get("sortWeights") {
        let weights = weights
            .as_object()
            .ok_or_else(|| "sortWeights 必须是 JSON 对象".to_string())?;
        for (key, value) in weights {
            if key.trim().is_empty() {
                return Err("sortWeights 不允许空键".to_string());
            }
            if value.as_i64().is_none() {
                return Err(format!("sortWeights.{key} 必须是有限整数"));
            }
        }
    }
    if let Some(models) = manifest.get("commonProbeModels") {
        let models = models
            .as_object()
            .ok_or_else(|| "commonProbeModels 必须是 JSON 对象".to_string())?;
        for (group, list) in models {
            if group.trim().is_empty() {
                return Err("commonProbeModels 不允许空分组名".to_string());
            }
            let list = list
                .as_array()
                .ok_or_else(|| format!("commonProbeModels.{group} 必须是字符串数组"))?;
            for (index, model) in list.iter().enumerate() {
                let valid = model.as_str().is_some_and(|name| !name.trim().is_empty());
                if !valid {
                    return Err(format!(
                        "commonProbeModels.{group}[{index}] 必须是非空字符串"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// 校验单个应用的增量补丁结构（`upsert` / `hide`），并交给应用专属校验器逐项检查。
fn validate_app_patch<F>(
    manifest: &Map<String, Value>,
    app_key: &str,
    mut validate_item: F,
) -> Result<(), String>
where
    F: FnMut(&Map<String, Value>, usize) -> Result<(), String>,
{
    let Some(node) = manifest.get(app_key) else {
        return Ok(());
    };
    let node = node
        .as_object()
        .ok_or_else(|| format!("{app_key} 必须是 JSON 对象"))?;
    for key in node.keys() {
        if key != "upsert" && key != "hide" {
            return Err(format!("{app_key} 包含不允许的键: {key}"));
        }
    }
    if let Some(upsert) = node.get("upsert") {
        let items = upsert
            .as_array()
            .ok_or_else(|| format!("{app_key}.upsert 必须是数组"))?;
        let mut names = BTreeSet::new();
        for (index, item) in items.iter().enumerate() {
            let item = item
                .as_object()
                .ok_or_else(|| format!("{app_key}.upsert[{index}] 必须是 JSON 对象"))?;
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .ok_or_else(|| format!("{app_key}.upsert[{index}].name 必须是非空字符串"))?;
            if !names.insert(name.to_string()) {
                return Err(format!("{app_key}.upsert 中存在重复的预设名称: {name}"));
            }
            validate_item(item, index)?;
        }
    }
    if let Some(hide) = node.get("hide") {
        let names = hide
            .as_array()
            .ok_or_else(|| format!("{app_key}.hide 必须是字符串数组"))?;
        for (index, name) in names.iter().enumerate() {
            let valid = name.as_str().is_some_and(|name| !name.trim().is_empty());
            if !valid {
                return Err(format!("{app_key}.hide[{index}] 必须是非空字符串"));
            }
        }
    }
    Ok(())
}

fn validate_claude_upsert_item(item: &Map<String, Value>, index: usize) -> Result<(), String> {
    let settings = item
        .get("settingsConfig")
        .ok_or_else(|| format!("claude.upsert[{index}].settingsConfig 缺失"))?
        .as_object()
        .ok_or_else(|| format!("claude.upsert[{index}].settingsConfig 必须是 JSON 对象"))?;
    if settings.len() != 1 || !settings.contains_key("env") {
        return Err(format!(
            "claude.upsert[{index}].settingsConfig 顶层只允许 env 键"
        ));
    }
    let env = settings
        .get("env")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("claude.upsert[{index}].settingsConfig.env 必须是 JSON 对象"))?;
    let mut anthropic_base_url: Option<&str> = None;
    for (key, value) in env {
        if !(crate::live::floor::claude_floor_env(key)
            || crate::live::floor::claude_exclusive_env(key))
        {
            return Err(format!(
                "claude.upsert[{index}].settingsConfig.env 包含非白名单键: {key}"
            ));
        }
        if key == "ANTHROPIC_BASE_URL" {
            match value {
                Value::String(url) => {
                    validate_http_url(
                        &format!("claude.upsert[{index}].settingsConfig.env.ANTHROPIC_BASE_URL"),
                        url,
                    )?;
                    if !url.is_empty() {
                        anthropic_base_url = Some(url.as_str());
                    }
                }
                _ => {
                    return Err(format!(
                        "claude.upsert[{index}].settingsConfig.env.ANTHROPIC_BASE_URL 必须是字符串"
                    ));
                }
            }
        }
    }
    // 模型列表地址会带上同项 API Key 发起请求：必须与 ANTHROPIC_BASE_URL 严格
    // 同源；基准缺失、为空或不可解析时整份拒绝，防止凭据跨源外泄。
    if let Some(models_url) = item.get("modelsUrl") {
        if !models_url.is_null() {
            let models_url = models_url
                .as_str()
                .ok_or_else(|| format!("claude.upsert[{index}].modelsUrl 必须是字符串"))?;
            validate_same_origin_url(
                &format!("claude.upsert[{index}].modelsUrl"),
                models_url,
                &format!("claude.upsert[{index}].settingsConfig.env.ANTHROPIC_BASE_URL"),
                anthropic_base_url,
            )?;
        }
    }
    if let Some(stack_models) = item.get("stackModels") {
        let stack_models = stack_models
            .as_array()
            .ok_or_else(|| format!("claude.upsert[{index}].stackModels 必须是数组"))?;
        for (model_index, model) in stack_models.iter().enumerate() {
            let model = model.as_object().ok_or_else(|| {
                format!("claude.upsert[{index}].stackModels[{model_index}] 必须是 JSON 对象")
            })?;
            let valid = model
                .get("model")
                .and_then(Value::as_str)
                .is_some_and(|name| !name.trim().is_empty());
            if !valid {
                return Err(format!(
                    "claude.upsert[{index}].stackModels[{model_index}].model 必须是非空字符串"
                ));
            }
        }
    }
    Ok(())
}

/// 递归扫描 Codex `config` TOML：任意层级命中凭据键时，只允许空字符串，其余
/// 任何值（表、数组、数字、布尔、非空字符串）整份拒绝。
fn scan_forbidden_toml_table(table: &toml::Table, path: &str) -> Result<(), String> {
    for (key, value) in table {
        let child_path = format!("{path}.{key}");
        if is_manifest_credential_key(key) {
            match value {
                toml::Value::String(secret) if secret.is_empty() => {}
                _ => {
                    return Err(format!("codex config 包含非空凭据字段: {child_path}"));
                }
            }
        }
        scan_forbidden_toml_value(value, &child_path)?;
    }
    Ok(())
}

fn scan_forbidden_toml_value(value: &toml::Value, path: &str) -> Result<(), String> {
    match value {
        toml::Value::Table(table) => scan_forbidden_toml_table(table, path),
        toml::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                scan_forbidden_toml_value(item, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_codex_upsert_item(item: &Map<String, Value>, index: usize) -> Result<(), String> {
    let auth_value = item
        .get("auth")
        .ok_or_else(|| format!("codex.upsert[{index}].auth 必须是 JSON 对象"))?;
    let auth = auth_value
        .as_object()
        .ok_or_else(|| format!("codex.upsert[{index}].auth 必须是 JSON 对象"))?;
    // 单一事实源：Codex 自己会优先用于登录的凭据材料一律拒绝。
    if crate::codex_config::codex_auth_has_credential_login_material(auth_value) {
        return Err(format!(
            "codex.upsert[{index}].auth 不得包含登录凭据（tokens / personal_access_token / agent_identity / bedrock_api_key 等）"
        ));
    }
    // 顶层键白名单：仅允许空对象或仅含空值 OpenAI API Key 的对象。
    for key in auth.keys() {
        if key != "OPENAI_API_KEY" {
            return Err(format!(
                "codex.upsert[{index}].auth 只允许 OPENAI_API_KEY 空值，包含不允许的键: {key}"
            ));
        }
    }
    if let Some(value) = auth.get("OPENAI_API_KEY") {
        match value {
            Value::Null => {}
            Value::String(secret) if secret.is_empty() => {}
            _ => {
                return Err(format!(
                    "codex.upsert[{index}].auth.OPENAI_API_KEY 仅允许 null 或空字符串"
                ));
            }
        }
    }

    let config = item
        .get("config")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("codex.upsert[{index}].config 必须是 TOML 字符串"))?;
    let table = toml::from_str::<toml::Table>(config).map_err(|error| {
        format!(
            "codex.upsert[{index}].config 不是合法 TOML: {}",
            // TOML 诊断会引用源码行，可能包含清单中的凭据原文，日志语境下先剥掉。
            crate::error_for_log(&error.to_string())
        )
    })?;
    for key in table.keys() {
        if !CODEX_ALLOWED_TOP_LEVEL_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "codex.upsert[{index}].config 包含不允许的顶层键: {key}"
            ));
        }
    }
    scan_forbidden_toml_table(&table, &format!("codex.upsert[{index}].config"))?;
    if let Some(providers) = table.get("model_providers") {
        let providers = providers.as_table().ok_or_else(|| {
            format!("codex.upsert[{index}].config.model_providers 必须是 TOML 表")
        })?;
        for (provider_id, provider) in providers {
            let provider = provider.as_table().ok_or_else(|| {
                format!("codex.upsert[{index}].config.model_providers.{provider_id} 必须是 TOML 表")
            })?;
            // 显式白名单：与 `deeplink::codex_link::TABLE_KEYS` 的对齐清单收口，
            // 白名单外的键（凭据承载键、环境变量取 Key、未来新增键）无论值是否
            // 为空都整份拒绝，避免未识别的键默认放行。
            for key in provider.keys() {
                if !CODEX_ALLOWED_PROVIDER_KEYS.contains(&key.as_str()) {
                    return Err(format!(
                        "codex.upsert[{index}].config.model_providers.{provider_id} 包含不允许的键: {key}"
                    ));
                }
            }
            let mut validated_base_url: Option<&str> = None;
            if let Some(base_url) = provider.get("base_url") {
                let base_url = base_url.as_str().ok_or_else(|| {
                    format!(
                        "codex.upsert[{index}].config.model_providers.{provider_id}.base_url 必须是字符串"
                    )
                })?;
                validate_http_url(
                    &format!("codex.upsert[{index}].config.model_providers.{provider_id}.base_url"),
                    base_url,
                )?;
                validated_base_url = Some(base_url);
            }
            if let Some(catalog_url) = provider.get("model_catalog_url") {
                let catalog_url = catalog_url.as_str().ok_or_else(|| {
                    format!(
                        "codex.upsert[{index}].config.model_providers.{provider_id}.model_catalog_url 必须是字符串"
                    )
                })?;
                // Codex 拉取模型目录时会带上该供应商的鉴权，目录地址必须与请求
                // 地址严格同源（协议、主机、端口一致），与
                // `deeplink::codex_link::check_catalog_origin` 口径一致。
                validate_same_origin_url(
                    &format!(
                        "codex.upsert[{index}].config.model_providers.{provider_id}.model_catalog_url"
                    ),
                    catalog_url,
                    &format!(
                        "codex.upsert[{index}].config.model_providers.{provider_id}.base_url"
                    ),
                    validated_base_url,
                )?;
            }
        }
    }
    Ok(())
}

fn validate_claude_desktop_upsert_item(
    item: &Map<String, Value>,
    index: usize,
) -> Result<(), String> {
    let mode = item
        .get("mode")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("claudeDesktop.upsert[{index}].mode 必须是字符串"))?;
    if mode != "direct" && mode != "proxy" {
        return Err(format!(
            "claudeDesktop.upsert[{index}].mode 必须是 direct 或 proxy"
        ));
    }
    if let Some(routes) = item.get("modelRoutes") {
        let routes = routes
            .as_array()
            .ok_or_else(|| format!("claudeDesktop.upsert[{index}].modelRoutes 必须是数组"))?;
        for (route_index, route) in routes.iter().enumerate() {
            let route = route.as_object().ok_or_else(|| {
                format!("claudeDesktop.upsert[{index}].modelRoutes[{route_index}] 必须是 JSON 对象")
            })?;
            for key in ["routeId", "upstreamModel"] {
                let valid = route
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.trim().is_empty());
                if !valid {
                    return Err(format!(
                        "claudeDesktop.upsert[{index}].modelRoutes[{route_index}].{key} 必须是非空字符串"
                    ));
                }
            }
        }
    }
    Ok(())
}

fn validate_gemini_upsert_item(item: &Map<String, Value>, index: usize) -> Result<(), String> {
    let settings = item
        .get("settingsConfig")
        .ok_or_else(|| format!("gemini.upsert[{index}].settingsConfig 缺失"))?
        .as_object()
        .ok_or_else(|| format!("gemini.upsert[{index}].settingsConfig 必须是 JSON 对象"))?;
    if settings.is_empty() {
        return Ok(());
    }
    if settings.len() != 1 || !settings.contains_key("env") {
        return Err(format!(
            "gemini.upsert[{index}].settingsConfig 非空时只允许 env 键"
        ));
    }
    let env = settings
        .get("env")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("gemini.upsert[{index}].settingsConfig.env 必须是 JSON 对象"))?;
    if let Some(value) = env.get("GOOGLE_GEMINI_BASE_URL") {
        match value {
            Value::String(url) => validate_http_url(
                &format!("gemini.upsert[{index}].settingsConfig.env.GOOGLE_GEMINI_BASE_URL"),
                url,
            )?,
            _ => {
                return Err(format!(
                    "gemini.upsert[{index}].settingsConfig.env.GOOGLE_GEMINI_BASE_URL 必须是字符串"
                ));
            }
        }
    }
    Ok(())
}

/// 校验远端清单并给出仲裁结论。
///
/// 返回 `Err` 表示清单结构或安全白名单不通过（整份拒绝）；返回
/// [`ManifestArbitration::Incompatible`] 表示 Schema / 最低应用版本不兼容；
/// 返回 `Active` / `Outdated` 表示版本仲裁结果。
pub fn validate_manifest_for_app(
    manifest: &Value,
    current_app_version: &str,
    builtin_version: &str,
) -> Result<ManifestArbitration, String> {
    let object = manifest
        .as_object()
        .ok_or_else(|| "预设清单必须是 JSON 对象".to_string())?;
    let schema_version = object
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .filter(|version| *version > 0)
        .ok_or_else(|| "schemaVersion 必须是正整数".to_string())?;
    if schema_version != u64::from(SUPPORTED_PRESET_SCHEMA_VERSION) {
        return Ok(ManifestArbitration::Incompatible);
    }
    for key in object.keys() {
        if !MANIFEST_TOP_LEVEL_KEYS.contains(&key.as_str()) {
            return Err(format!("预设清单包含不允许的顶层键: {key}"));
        }
    }
    let manifest_version = object
        .get("manifestVersion")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .ok_or_else(|| "manifestVersion 必须是非空字符串".to_string())?;
    if parse_dot_version(manifest_version).is_none() {
        return Err(format!(
            "manifestVersion 必须是点分数字版本: {manifest_version}"
        ));
    }
    if let Some(min_app_version) = object.get("minAppVersion") {
        let min_app_version = min_app_version
            .as_str()
            .ok_or_else(|| "minAppVersion 必须是字符串".to_string())?
            .trim();
        if !min_app_version.is_empty() {
            match compare_semver(current_app_version, min_app_version) {
                Some(Ordering::Less) => return Ok(ManifestArbitration::Incompatible),
                Some(_) => {}
                None => {
                    return Err(format!(
                        "minAppVersion 不是合法的语义化版本: {min_app_version}"
                    ));
                }
            }
        }
    }
    scan_forbidden_fields(manifest, "$")?;
    validate_url_fields(manifest, "$")?;
    validate_optional_maps(object)?;
    validate_app_patch(object, "claude", validate_claude_upsert_item)?;
    validate_app_patch(object, "codex", validate_codex_upsert_item)?;
    validate_app_patch(object, "claudeDesktop", validate_claude_desktop_upsert_item)?;
    validate_app_patch(object, "gemini", validate_gemini_upsert_item)?;
    match compare_dot_version(manifest_version, builtin_version) {
        Some(Ordering::Greater) => Ok(ManifestArbitration::Active),
        Some(_) => Ok(ManifestArbitration::Outdated),
        None => Err(format!("内置预设版本号无效: {builtin_version}")),
    }
}

/// 读取当前生效的远端预设载荷；缓存缺失/损坏/不兼容时静默降级为内置基线。
pub fn get_cached_remote_presets() -> RemotePresetsPayload {
    let mut cache = read_cache();
    sanitize_cached_manifest(&mut cache);
    build_payload(&cache)
}

/// 读取设置页展示的同步状态（含内存态 `last_error`）。
pub fn get_preset_sync_status() -> PresetSyncStatus {
    let mut cache = read_cache();
    sanitize_cached_manifest(&mut cache);
    let payload = build_payload(&cache);
    PresetSyncStatus {
        enabled: crate::settings::get_preset_sync_enabled(),
        effective_version: payload.effective_version,
        builtin_version: payload.builtin_version,
        source: payload.source,
        source_url: payload.source_url,
        fetched_at: payload.fetched_at,
        last_checked_at: payload.last_checked_at,
        notes: payload.notes,
        last_error: last_error(),
    }
}

/// 用调用方提供的 HTTP 客户端从指定地址刷新清单（单测注入本地 mock 服务使用；
/// 生产路径由 [`refresh_remote_presets`] 传入 `https_only` 客户端）。
pub(crate) async fn refresh_from_url_with_client(
    client: &reqwest::Client,
    url: &str,
) -> Result<PresetRefreshResult, String> {
    let _refresh = refresh_lock().lock().await;
    match refresh_inner(client, url).await {
        Ok(result) => {
            set_last_error(None);
            Ok(result)
        }
        Err(error) => {
            set_last_error(Some(error.clone()));
            Err(error)
        }
    }
}

async fn refresh_inner(client: &reqwest::Client, url: &str) -> Result<PresetRefreshResult, String> {
    let mut cache = read_cache_async().await?;
    sanitize_cached_manifest(&mut cache);
    let before = build_payload(&cache);

    let mut request = client
        .get(url)
        .header(reqwest::header::ACCEPT_ENCODING, "gzip")
        .timeout(FETCH_TIMEOUT);
    if let Some(etag) = cache
        .etag
        .as_deref()
        .map(str::trim)
        .filter(|etag| !etag.is_empty())
    {
        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
    }

    let mut response = request.send().await.map_err(|error| {
        format!(
            "预设清单请求失败: {}",
            crate::proxy::error::describe_reqwest_error(error)
        )
    })?;
    let checked_at = now_millis();

    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        // 304 严格跳过磁盘写入：仅刷新内存态检查时间，载荷内容沿用现有缓存。
        record_last_checked_at(checked_at);
        let after = build_payload(&cache);
        let updated = effective_content_changed(&before, &after);
        return Ok(PresetRefreshResult {
            updated,
            not_modified: true,
            payload: after,
        });
    }

    let status = response.status();
    if !status.is_success() {
        return Err(format!("预设清单返回 HTTP {status}"));
    }

    if let Some(length) = response.content_length() {
        if length > MAX_MANIFEST_BYTES as u64 {
            return Err(format!(
                "预设清单响应超过 {} 字节上限（Content-Length: {length}）",
                MAX_MANIFEST_BYTES
            ));
        }
    }
    let encoding = crate::proxy::content_encoding::get_content_encoding(response.headers());
    let mut encoded_body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        format!(
            "读取预设清单响应失败: {}",
            crate::proxy::error::describe_reqwest_error(error)
        )
    })? {
        if encoded_body.len() > MAX_MANIFEST_BYTES
            || chunk.len() > MAX_MANIFEST_BYTES - encoded_body.len()
        {
            return Err(format!("预设清单响应超过 {} 字节上限", MAX_MANIFEST_BYTES));
        }
        encoded_body.extend_from_slice(&chunk);
    }
    let body = match encoding {
        Some(encoding) => match crate::proxy::content_encoding::decompress_body_with_limit(
            &encoding,
            &encoded_body,
            MAX_MANIFEST_BYTES,
        ) {
            Ok(Some(decompressed)) => decompressed,
            Ok(None) => {
                return Err(format!("不支持的预设清单 content-encoding: {encoding}"));
            }
            Err(error) => return Err(format!("解压预设清单失败: {error}")),
        },
        None => encoded_body,
    };
    let manifest: Value =
        serde_json::from_slice(&body).map_err(|error| format!("预设清单不是合法 JSON: {error}"))?;
    let arbitration = validate_manifest_for_app(
        &manifest,
        env!("CARGO_PKG_VERSION"),
        BUILTIN_PRESET_MANIFEST_VERSION,
    )?;
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    match arbitration {
        ManifestArbitration::Active => {
            cache.etag = etag;
            cache.fetched_at = Some(checked_at);
            cache.last_checked_at = Some(checked_at);
            cache.source_url = url.to_string();
            cache.manifest = Some(manifest);
        }
        ManifestArbitration::Outdated => {
            // 远端版本不高于内置基线：丢弃覆盖内容，但仍记录 etag / 检查时间，
            // 下次条件请求命中 304 时无需重复下载。
            cache.etag = etag;
            cache.fetched_at = None;
            cache.last_checked_at = Some(checked_at);
            cache.source_url = url.to_string();
            cache.manifest = None;
        }
        ManifestArbitration::Incompatible => {
            return Err("远端预设清单与当前应用版本不兼容，已保留现有预设".to_string());
        }
    }
    // 200 成功：内存态与磁盘上的检查时间一并刷新（内存态保持单调）。
    record_last_checked_at(checked_at);
    let after = build_payload(&cache);
    let updated = effective_content_changed(&before, &after);
    write_cache_async(cache).await?;
    Ok(PresetRefreshResult {
        updated,
        not_modified: false,
        payload: after,
    })
}

/// 手动/后台刷新入口：强制使用全局代理通道的 HTTPS 客户端；有效清单变化时推送
/// `presets-updated` 事件。失败绝不覆盖磁盘上的既有缓存。
pub async fn refresh_remote_presets(
    app: Option<&tauri::AppHandle>,
) -> Result<PresetRefreshResult, String> {
    let client = crate::proxy::http_client::https_only()?;
    let result = refresh_from_url_with_client(&client, DEFAULT_PRESET_MANIFEST_URL).await?;
    if result.updated {
        if let Some(app) = app {
            if let Err(error) = app.emit(PRESETS_UPDATED_EVENT, &result.payload) {
                log::warn!("推送预设清单更新事件失败: {error}");
            }
        }
    }
    Ok(result)
}

/// 后台静默同步：启动 20 秒后首次检查，此后每 6 小时一次；开关关闭时跳过网络请求。
pub fn spawn_background_loop(app: tauri::AppHandle) {
    if cfg!(test) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            if crate::settings::get_preset_sync_enabled() {
                match refresh_remote_presets(Some(&app)).await {
                    Ok(result) if result.updated => log::info!(
                        "预设清单已更新到 {}（来源: {}）",
                        result.payload.effective_version,
                        result.payload.source
                    ),
                    Ok(_) => log::debug!("预设清单已是最新"),
                    Err(error) => log::warn!("预设清单后台检查失败: {error}"),
                }
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestHome;
    use axum::body::Body;
    use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
    use axum::response::Response;
    use axum::routing::get;
    use axum::Router;
    use serde_json::json;
    use std::sync::Arc;

    fn isolated_home() -> TestHome {
        // 共享 `TestHome` 创建与销毁时都会重载设置缓存，确保 `SETTINGS_STORE`
        // 在串行用例之间同样隔离；内存态（last_error / last_checked_at）不随
        // 临时目录销毁，必须显式重置，否则 304 时间与错误信息会串扰。
        let home = TestHome::new();
        reset_runtime_state();
        home
    }

    fn test_manifest(version: &str) -> Value {
        json!({
            "schemaVersion": 1,
            "manifestVersion": version,
            "minAppVersion": "4.0.0",
            "updatedAt": "2026-12-13T00:00:00+08:00",
            "notes": "测试清单",
            "claude": { "upsert": [], "hide": [] },
            "codex": { "upsert": [], "hide": [] },
            "claudeDesktop": { "upsert": [], "hide": [] },
            "gemini": { "upsert": [], "hide": [] },
            "searchAliases": {},
            "sortWeights": {},
            "commonProbeModels": {}
        })
    }

    fn claude_manifest_with_env(env: Value) -> Value {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["claude"] = json!({
            "upsert": [{
                "name": "Test Claude",
                "websiteUrl": "https://example.com/",
                "settingsConfig": { "env": env }
            }],
            "hide": []
        });
        manifest
    }

    fn claude_manifest_with_models_url(env: Value, models_url: Value) -> Value {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["claude"] = json!({
            "upsert": [{
                "name": "Test Claude",
                "websiteUrl": "https://example.com/",
                "modelsUrl": models_url,
                "settingsConfig": { "env": env }
            }],
            "hide": []
        });
        manifest
    }

    fn codex_manifest_with_config(config: &str) -> Value {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["codex"] = json!({
            "upsert": [{
                "name": "Test Codex",
                "auth": {},
                "config": config
            }],
            "hide": []
        });
        manifest
    }

    fn codex_manifest_with_auth(auth: Value) -> Value {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["codex"] = json!({
            "upsert": [{
                "name": "Test Codex",
                "auth": auth,
                "config": "model = \"gpt-5\"\n"
            }],
            "hide": []
        });
        manifest
    }

    fn validate(manifest: &Value) -> Result<ManifestArbitration, String> {
        validate_manifest_for_app(
            manifest,
            env!("CARGO_PKG_VERSION"),
            BUILTIN_PRESET_MANIFEST_VERSION,
        )
    }

    fn test_client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("test client")
    }

    #[derive(Clone)]
    struct MockResponse {
        status: StatusCode,
        headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
    }

    type Responder = Arc<dyn Fn(Option<String>) -> MockResponse + Send + Sync>;

    async fn spawn_mock_server(responder: Responder) -> (String, Arc<Mutex<Vec<Option<String>>>>) {
        let seen: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_for_handler = seen.clone();
        let app = Router::new().route(
            "/manifest.json",
            get(move |headers: HeaderMap| {
                let responder = responder.clone();
                let seen = seen_for_handler.clone();
                async move {
                    let if_none_match = headers
                        .get(header::IF_NONE_MATCH)
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_string);
                    seen.lock().expect("seen lock").push(if_none_match.clone());
                    let mock = responder(if_none_match);
                    let mut response = Response::new(Body::from(mock.body));
                    *response.status_mut() = mock.status;
                    for (name, value) in mock.headers {
                        response.headers_mut().insert(
                            header::HeaderName::from_static(name),
                            HeaderValue::from_str(&value).expect("header value"),
                        );
                    }
                    response
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{address}/manifest.json"), seen)
    }

    fn json_response(manifest: &Value, etag: Option<&str>) -> MockResponse {
        let body = serde_json::to_vec(manifest).expect("serialize manifest");
        let mut headers = vec![("content-type", "application/json".to_string())];
        if let Some(etag) = etag {
            headers.push(("etag", etag.to_string()));
        }
        MockResponse {
            status: StatusCode::OK,
            headers,
            body,
        }
    }

    fn seed_valid_cache(manifest: &Value) {
        let cache = PresetCacheFile {
            etag: Some("\"old\"".to_string()),
            fetched_at: Some(1_700_000_000_000),
            last_checked_at: Some(1_700_000_000_000),
            source_url: DEFAULT_PRESET_MANIFEST_URL.to_string(),
            manifest: Some(manifest.clone()),
        };
        write_cache(&cache).expect("seed cache");
    }

    /// 仓库清单是否携带任意非空增量内容：四个应用的 `upsert` / `hide` 数组，
    /// 或 `searchAliases` / `sortWeights` / `commonProbeModels` 对象，任一非空
    /// 即视为需要热更新发布的补丁内容。缺失字段、空数组与空对象按无内容处理。
    fn manifest_has_patch_content(manifest: &Value) -> bool {
        const APP_KEYS: &[&str] = &["claude", "codex", "claudeDesktop", "gemini"];
        let has_app_patch = APP_KEYS.iter().any(|app_key| {
            manifest
                .get(*app_key)
                .and_then(Value::as_object)
                .is_some_and(|node| {
                    ["upsert", "hide"].iter().any(|patch_key| {
                        node.get(*patch_key)
                            .and_then(Value::as_array)
                            .is_some_and(|items| !items.is_empty())
                    })
                })
        });
        if has_app_patch {
            return true;
        }
        ["searchAliases", "sortWeights", "commonProbeModels"]
            .iter()
            .any(|key| {
                manifest
                    .get(*key)
                    .and_then(Value::as_object)
                    .is_some_and(|map| !map.is_empty())
            })
    }

    #[test]
    fn repository_manifest_passes_validation() {
        let raw = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../presets/manifest.json"
        ));
        let manifest: Value = serde_json::from_str(raw).expect("repository manifest is valid JSON");
        let arbitration = validate_manifest_for_app(
            &manifest,
            env!("CARGO_PKG_VERSION"),
            BUILTIN_PRESET_MANIFEST_VERSION,
        )
        .expect("repository manifest passes validation");
        assert_eq!(
            manifest["schemaVersion"],
            json!(SUPPORTED_PRESET_SCHEMA_VERSION)
        );
        let manifest_version = manifest["manifestVersion"]
            .as_str()
            .expect("manifestVersion is a string");
        let ordering = compare_dot_version(manifest_version, BUILTIN_PRESET_MANIFEST_VERSION)
            .expect("manifestVersion is a dot version");
        assert!(
            matches!(ordering, Ordering::Greater | Ordering::Equal),
            "仓库清单版本 {manifest_version} 不得低于内置基线 {BUILTIN_PRESET_MANIFEST_VERSION}"
        );
        // 只要仓库清单携带任意非空增量内容，版本号就必须严格高于内置基线，
        // 否则会被版本仲裁判为 Outdated，热更新内容永远不会生效。
        if manifest_has_patch_content(&manifest) {
            assert_eq!(
                ordering,
                Ordering::Greater,
                "仓库清单包含非空增量内容时，manifestVersion {manifest_version} 必须严格高于内置基线 {BUILTIN_PRESET_MANIFEST_VERSION}"
            );
        }
        // 基线相等时回退内置；高于基线时必须作为活跃覆盖生效。允许后续只改
        // presets/manifest.json 递增版本推送 main，不锁定补丁内容。
        let expected = match ordering {
            Ordering::Greater => ManifestArbitration::Active,
            Ordering::Equal => ManifestArbitration::Outdated,
            Ordering::Less => unreachable!("版本下限已在上面断言"),
        };
        assert_eq!(arbitration, expected);
    }

    #[test]
    fn unsupported_schema_version_is_incompatible() {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["schemaVersion"] = json!(2);
        assert_eq!(
            validate(&manifest).unwrap(),
            ManifestArbitration::Incompatible
        );
    }

    #[test]
    fn higher_min_app_version_is_incompatible() {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["minAppVersion"] = json!("99.0.0");
        assert_eq!(
            validate(&manifest).unwrap(),
            ManifestArbitration::Incompatible
        );
    }

    #[test]
    fn manifest_version_not_newer_than_builtin_falls_back() {
        for version in ["2026.12.13.1", "2026.12.13.0", "2026.12.1"] {
            let manifest = test_manifest(version);
            assert_eq!(
                validate(&manifest).unwrap(),
                ManifestArbitration::Outdated,
                "{version}"
            );
        }
    }

    #[test]
    fn manifest_version_compares_numeric_segments() {
        assert_eq!(
            compare_dot_version("2026.12.13.10", "2026.12.13.2"),
            Some(Ordering::Greater)
        );
        assert_eq!(
            compare_dot_version("2026.12.13.2", "2026.12.13.10"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_dot_version("2026.12.13", "2026.12.13.0"),
            Some(Ordering::Equal)
        );
        assert_eq!(compare_dot_version("2026.12.13", "not-a-version"), None);

        let manifest = test_manifest("2026.12.13.10");
        assert_eq!(
            validate_manifest_for_app(&manifest, "4.0.59", "2026.12.13.2").unwrap(),
            ManifestArbitration::Active
        );
    }

    #[test]
    fn non_empty_credentials_are_rejected() {
        for key in ["ANTHROPIC_AUTH_TOKEN", "OPENAI_API_KEY", "GEMINI_API_KEY"] {
            let mut env = Map::new();
            env.insert(key.to_string(), json!("sk-test-secret"));
            env.insert(
                "ANTHROPIC_BASE_URL".to_string(),
                json!("https://example.com/"),
            );
            let manifest = claude_manifest_with_env(Value::Object(env));
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("凭据"), "{key}: {error}");
        }
        // 空字符串与 null 允许。
        let mut env = Map::new();
        env.insert("ANTHROPIC_AUTH_TOKEN".to_string(), json!(""));
        env.insert("ANTHROPIC_API_KEY".to_string(), Value::Null);
        env.insert(
            "ANTHROPIC_BASE_URL".to_string(),
            json!("https://example.com/"),
        );
        let manifest = claude_manifest_with_env(Value::Object(env));
        assert_eq!(validate(&manifest).unwrap(), ManifestArbitration::Active);
    }

    #[test]
    fn claude_credential_bypass_variants_are_rejected() {
        for key in [
            "ANTHROPIC_CUSTOM_HEADERS",
            "AWS_SESSION_TOKEN",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "anthropic_api_key",
        ] {
            let mut env = Map::new();
            env.insert(
                "ANTHROPIC_BASE_URL".to_string(),
                json!("https://example.com/"),
            );
            env.insert(key.to_string(), json!("sk-test-secret"));
            let manifest = claude_manifest_with_env(Value::Object(env));
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("凭据"), "{key}: {error}");
        }
        // 纯空白字符串同样视为非空凭据。
        let mut env = Map::new();
        env.insert(
            "ANTHROPIC_BASE_URL".to_string(),
            json!("https://example.com/"),
        );
        env.insert("ANTHROPIC_CUSTOM_HEADERS".to_string(), json!("   "));
        let manifest = claude_manifest_with_env(Value::Object(env));
        let error = validate(&manifest).unwrap_err();
        assert!(error.contains("凭据"), "{error}");
    }

    #[test]
    fn claude_non_credential_keys_are_not_misflagged() {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["claude"] = json!({
            "upsert": [{
                "name": "Metadata Claude",
                "websiteUrl": "https://example.com/",
                "nameKey": "stable-name",
                "planKey": "plan-a",
                "regionKey": "cn",
                "partnerPromotionKey": "promo",
                "apiKeyUrl": "https://example.com/keys",
                "apiKeyField": "apiKey",
                "settingsConfig": {
                    "env": {
                        "ANTHROPIC_BASE_URL": "https://api.example.com/",
                        "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "64000",
                        "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "200000"
                    }
                }
            }],
            "hide": []
        });
        assert_eq!(validate(&manifest).unwrap(), ManifestArbitration::Active);
    }

    #[test]
    fn gemini_credentials_are_rejected() {
        for key in [
            "GEMINI_CLI_CUSTOM_HEADERS",
            "GOOGLE_API_KEY",
            "CUSTOM_SECRET",
        ] {
            let mut env = Map::new();
            env.insert(
                "GOOGLE_GEMINI_BASE_URL".to_string(),
                json!("https://gemini.example.com"),
            );
            env.insert(key.to_string(), json!("secret"));
            let mut manifest = test_manifest("2026.12.13.2");
            manifest["gemini"] = json!({
                "upsert": [{
                    "name": "Gemini Evil",
                    "settingsConfig": { "env": env }
                }],
                "hide": []
            });
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("凭据"), "{key}: {error}");
        }
    }

    #[test]
    fn codex_auth_credential_material_is_rejected() {
        for auth in [
            json!({ "tokens": { "access_token": "at" } }),
            json!({ "tokens": { "id_token": "id" } }),
            json!({ "tokens": { "refresh_token": "rt" } }),
            json!({ "personal_access_token": "pat" }),
            json!({ "agent_identity": "agent" }),
            json!({ "bedrock_api_key": "bedrock" }),
        ] {
            let manifest = codex_manifest_with_auth(auth.clone());
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("凭据"), "{auth}: {error}");
        }
    }

    #[test]
    fn codex_auth_non_whitelisted_keys_are_rejected() {
        for auth in [
            json!({ "tokens": {} }),
            json!({ "auth_mode": "chatgpt" }),
            json!({ "last_refresh": "2026-12-13T00:00:00Z" }),
        ] {
            let manifest = codex_manifest_with_auth(auth.clone());
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("不允许"), "{auth}: {error}");
        }
    }

    #[test]
    fn codex_auth_empty_shapes_are_allowed() {
        for auth in [
            json!({}),
            json!({ "OPENAI_API_KEY": "" }),
            json!({ "OPENAI_API_KEY": null }),
        ] {
            let manifest = codex_manifest_with_auth(auth.clone());
            assert_eq!(
                validate(&manifest).unwrap(),
                ManifestArbitration::Active,
                "{auth}"
            );
        }
    }

    #[test]
    fn codex_toml_non_whitelisted_provider_keys_are_rejected() {
        for key in [
            "auth",
            "aws",
            "gateway_oauth",
            "env_http_headers",
            "env_key",
            "env_key_instructions",
            "http_headers",
            "experimental_bearer_token",
            "custom_unknown_key",
        ] {
            // 白名单外的键与值无关：非空值、空字符串与空表都必须整份拒绝。
            for value in ["\"placeholder\"", "\"\"", "{}"] {
                let config = format!(
                    "model = \"gpt-5\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://api.example.com/v1\"\n{key} = {value}\n"
                );
                let manifest = codex_manifest_with_config(&config);
                let error = validate(&manifest).unwrap_err();
                assert!(
                    error.contains("凭据") || error.contains("不允许"),
                    "{key} = {value}: {error}"
                );
            }
        }
    }

    #[test]
    fn codex_toml_nested_sensitive_keys_are_rejected() {
        for config in [
            "[model_providers.custom.http_headers]\nAuthorization = \"Bearer sk-test\"\n",
            "[model_providers.custom]\nenv_http_headers = { Authorization = \"ENV_TOKEN\" }\n",
            "[model_providers.custom]\nexperimental_bearer_token = \"sk-test\"\n",
            "[model_providers.custom]\napi_key = \"sk-test\"\n",
            "[model_providers.custom.extra]\naccess_token = \"sk-test\"\n",
        ] {
            let manifest = codex_manifest_with_config(config);
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("凭据"), "{config}: {error}");
        }
    }

    #[test]
    fn codex_toml_whitelisted_provider_keys_are_accepted() {
        // 13 个白名单键逐一覆盖，确认收紧为显式白名单后合法供应商表仍放行。
        let config = "model = \"gpt-5\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://api.example.com/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = false\nmodel_catalog_url = \"https://api.example.com/models.json\"\ncapabilities = [\"responses\"]\nquery_params = { api-version = \"2026-12-13\" }\nrequest_max_retries = 3\nstream_max_retries = 2\nstream_idle_timeout_ms = 30000\nwebsocket_connect_timeout_ms = 15000\nsupports_websockets = true\nsupports_standalone_web_search = false\n";
        let manifest = codex_manifest_with_config(config);
        assert_eq!(validate(&manifest).unwrap(), ManifestArbitration::Active);
    }

    #[test]
    fn codex_model_catalog_url_must_match_base_url_origin() {
        for (base_url, catalog_url) in [
            // 跨域名。
            (
                "https://api.example.com/v1",
                "https://catalog.example.net/models.json",
            ),
            // 跨端口（显式端口 vs 默认端口）。
            (
                "https://api.example.com:8443/v1",
                "https://api.example.com/models.json",
            ),
            // 跨协议（http vs https）。
            (
                "https://api.example.com/v1",
                "http://api.example.com/models.json",
            ),
            (
                "https://api.example.com/v1",
                "https://api.example.com:8443/models.json",
            ),
            // 含模板占位符的地址无法解析为标准 URL，没有可信的同源基准。
            (
                "https://api.example.com/v1",
                "https://${CATALOG_HOST}/models.json",
            ),
        ] {
            let config = format!(
                "model = \"gpt-5\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"{base_url}\"\nmodel_catalog_url = \"{catalog_url}\"\n"
            );
            let manifest = codex_manifest_with_config(&config);
            let error = validate(&manifest).unwrap_err();
            assert!(
                error.contains("同源"),
                "{base_url} vs {catalog_url}: {error}"
            );
        }
    }

    #[test]
    fn codex_model_catalog_url_without_base_url_is_rejected() {
        let config = "model = \"gpt-5\"\n\n[model_providers.custom]\nname = \"custom\"\nmodel_catalog_url = \"https://api.example.com/models.json\"\n";
        let manifest = codex_manifest_with_config(config);
        let error = validate(&manifest).unwrap_err();
        assert!(
            error.contains("同源") && error.contains("缺失或为空"),
            "{error}"
        );
    }

    #[test]
    fn codex_model_catalog_url_invalid_values_are_rejected() {
        // 非字符串。
        let config = "model = \"gpt-5\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://api.example.com/v1\"\nmodel_catalog_url = 42\n";
        let manifest = codex_manifest_with_config(config);
        let error = validate(&manifest).unwrap_err();
        assert!(error.contains("model_catalog_url"), "{error}");

        // 非法协议与含空白的字符串。
        for catalog_url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://api.example.com/models.json ",
        ] {
            let config = format!(
                "model = \"gpt-5\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://api.example.com/v1\"\nmodel_catalog_url = \"{catalog_url}\"\n"
            );
            let manifest = codex_manifest_with_config(&config);
            let error = validate(&manifest).unwrap_err();
            assert!(
                error.contains("协议") || error.contains("空格") || error.contains("控制字符"),
                "{catalog_url}: {error}"
            );
        }
    }

    #[test]
    fn codex_model_catalog_url_same_origin_is_accepted() {
        for (base_url, catalog_url) in [
            (
                "https://api.example.com/v1",
                "https://api.example.com/models.json",
            ),
            (
                "https://api.example.com:8443/v1",
                "https://api.example.com:8443/v1/models",
            ),
            (
                "http://127.0.0.1:8787/v1",
                "http://127.0.0.1:8787/models.json",
            ),
            ("http://[::1]:8787/v1", "http://[::1]:8787/models.json"),
        ] {
            let config = format!(
                "model = \"gpt-5\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"{base_url}\"\nmodel_catalog_url = \"{catalog_url}\"\n"
            );
            let manifest = codex_manifest_with_config(&config);
            assert_eq!(
                validate(&manifest).unwrap(),
                ManifestArbitration::Active,
                "{base_url} vs {catalog_url}"
            );
        }
    }

    #[test]
    fn usage_script_fields_are_rejected() {
        for key in ["usage_script", "usageScript", "USAGE_SCRIPT", "UsageScript"] {
            let mut env = Map::new();
            env.insert(
                "ANTHROPIC_BASE_URL".to_string(),
                json!("https://example.com/"),
            );
            env.insert(key.to_string(), json!("return 1"));
            let manifest = claude_manifest_with_env(Value::Object(env));
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("脚本"), "{key}: {error}");
        }
    }

    #[test]
    fn claude_settings_config_rejects_extra_top_level_keys() {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["claude"] = json!({
            "upsert": [{
                "name": "Test Claude",
                "settingsConfig": {
                    "env": { "ANTHROPIC_BASE_URL": "https://example.com/" },
                    "model": "claude-sonnet-5"
                }
            }],
            "hide": []
        });
        let error = validate(&manifest).unwrap_err();
        assert!(error.contains("settingsConfig"), "{error}");
    }

    #[test]
    fn claude_env_rejects_non_whitelisted_keys() {
        let manifest = claude_manifest_with_env(json!({
            "ANTHROPIC_BASE_URL": "https://example.com/",
            "API_TIMEOUT_MS": "60000"
        }));
        let error = validate(&manifest).unwrap_err();
        assert!(error.contains("非白名单"), "{error}");
    }

    #[test]
    fn codex_personal_preference_keys_are_rejected() {
        for key in ["sandbox_mode", "approval_policy", "projects"] {
            let mut manifest = test_manifest("2026.12.13.2");
            manifest["codex"] = json!({
                "upsert": [{
                    "name": "Test Codex",
                    "auth": {},
                    "config": format!("{key} = \"value\"\n")
                }],
                "hide": []
            });
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("不允许"), "{key}: {error}");
        }
    }

    #[test]
    fn invalid_url_protocols_are_rejected() {
        for (url, expected) in [
            ("file:///etc/passwd", "协议"),
            ("javascript:alert(1)", "协议"),
            (" https://example.com/", "空格"),
        ] {
            let mut manifest = test_manifest("2026.12.13.2");
            manifest["claude"] = json!({
                "upsert": [{
                    "name": "Test Claude",
                    "websiteUrl": url,
                    "settingsConfig": {
                        "env": { "ANTHROPIC_BASE_URL": "https://example.com/" }
                    }
                }],
                "hide": []
            });
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains(expected), "{url}: {error}");
        }

        let manifest = claude_manifest_with_env(json!({
            "ANTHROPIC_BASE_URL": "file:///tmp/claude.sock"
        }));
        let error = validate(&manifest).unwrap_err();
        assert!(error.contains("协议"), "{error}");
    }

    #[test]
    fn claude_models_url_same_origin_is_accepted() {
        for (base_url, models_url) in [
            (
                "https://api.example.com/v1",
                "https://api.example.com/v1/models",
            ),
            // 路径不同不影响同源；默认端口与显式默认端口视为同一端口。
            (
                "https://api.example.com/v1",
                "https://api.example.com:443/v1/models",
            ),
            ("http://127.0.0.1:8787/v1", "http://127.0.0.1:8787/models"),
        ] {
            let manifest = claude_manifest_with_models_url(
                json!({ "ANTHROPIC_BASE_URL": base_url }),
                json!(models_url),
            );
            assert_eq!(
                validate(&manifest).unwrap(),
                ManifestArbitration::Active,
                "{base_url} vs {models_url}"
            );
        }
    }

    #[test]
    fn claude_models_url_cross_origin_is_rejected() {
        for (base_url, models_url) in [
            // 跨域名。
            (
                "https://api.example.com/v1",
                "https://models.example.net/v1/models",
            ),
            // 跨端口（显式非默认端口）。
            (
                "https://api.example.com:8443/v1",
                "https://api.example.com/v1/models",
            ),
            // 跨协议（http vs https）。
            (
                "https://api.example.com/v1",
                "http://api.example.com/v1/models",
            ),
            // 默认端口与显式非默认端口。
            (
                "https://api.example.com/v1",
                "https://api.example.com:8443/v1/models",
            ),
        ] {
            let manifest = claude_manifest_with_models_url(
                json!({ "ANTHROPIC_BASE_URL": base_url }),
                json!(models_url),
            );
            let error = validate(&manifest).unwrap_err();
            assert!(
                error.contains("同源"),
                "{base_url} vs {models_url}: {error}"
            );
        }
    }

    #[test]
    fn claude_models_url_without_base_url_is_rejected() {
        // 缺失 ANTHROPIC_BASE_URL：没有可信的同源基准。
        let manifest =
            claude_manifest_with_models_url(json!({}), json!("https://api.example.com/v1/models"));
        let error = validate(&manifest).unwrap_err();
        assert!(
            error.contains("同源") && error.contains("缺失或为空"),
            "{error}"
        );

        // ANTHROPIC_BASE_URL 为空字符串同样视为缺失。
        let manifest = claude_manifest_with_models_url(
            json!({ "ANTHROPIC_BASE_URL": "" }),
            json!("https://api.example.com/v1/models"),
        );
        let error = validate(&manifest).unwrap_err();
        assert!(
            error.contains("同源") && error.contains("缺失或为空"),
            "{error}"
        );
    }

    #[test]
    fn claude_models_url_null_is_allowed_and_invalid_values_are_rejected() {
        // `null` 表示不提供模型列表地址，放行。
        let manifest = claude_manifest_with_models_url(
            json!({ "ANTHROPIC_BASE_URL": "https://api.example.com/v1" }),
            Value::Null,
        );
        assert_eq!(validate(&manifest).unwrap(), ManifestArbitration::Active);

        // 非字符串。
        let manifest = claude_manifest_with_models_url(
            json!({ "ANTHROPIC_BASE_URL": "https://api.example.com/v1" }),
            json!(42),
        );
        let error = validate(&manifest).unwrap_err();
        assert!(
            error.contains("modelsUrl") && error.contains("字符串"),
            "{error}"
        );

        // 非法协议。
        for models_url in ["file:///etc/passwd", "javascript:alert(1)"] {
            let manifest = claude_manifest_with_models_url(
                json!({ "ANTHROPIC_BASE_URL": "https://api.example.com/v1" }),
                json!(models_url),
            );
            let error = validate(&manifest).unwrap_err();
            assert!(error.contains("协议"), "{models_url}: {error}");
        }
    }

    #[test]
    fn valid_full_manifest_is_active() {
        let mut manifest = test_manifest("2026.12.13.2");
        manifest["claude"] = json!({
            "upsert": [{
                "name": "Claude A",
                "websiteUrl": "https://example.com/",
                "apiKeyUrl": "https://example.com/keys",
                "settingsConfig": {
                    "env": {
                        "ANTHROPIC_BASE_URL": "https://api.example.com/",
                        "ANTHROPIC_AUTH_TOKEN": "",
                        "ANTHROPIC_MODEL": "claude-sonnet-5"
                    }
                },
                "stackModels": [{ "model": "claude-sonnet-5" }]
            }],
            "hide": ["Old Claude"]
        });
        manifest["codex"] = json!({
            "upsert": [{
                "name": "Codex A",
                "websiteUrl": "https://example.com/",
                "auth": { "OPENAI_API_KEY": null },
                "config": "model_provider = \"custom\"\nmodel = \"gpt-5\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://api.example.com/v1\"\nwire_api = \"responses\"\n"
            }],
            "hide": []
        });
        manifest["claudeDesktop"] = json!({
            "upsert": [{
                "name": "Desktop A",
                "websiteUrl": "https://example.com/",
                "mode": "direct",
                "baseUrl": "https://desktop.example.com",
                "modelRoutes": [{
                    "routeId": "claude-sonnet-5",
                    "upstreamModel": "gpt-5"
                }]
            }],
            "hide": []
        });
        manifest["gemini"] = json!({
            "upsert": [{
                "name": "Gemini A",
                "websiteUrl": "https://example.com/",
                "settingsConfig": {
                    "env": { "GOOGLE_GEMINI_BASE_URL": "https://gemini.example.com" }
                },
                "baseURL": "https://gemini.example.com",
                "endpointCandidates": ["https://gemini.example.com"]
            }],
            "hide": []
        });
        manifest["searchAliases"] = json!({ "Claude A": "alias" });
        manifest["sortWeights"] = json!({ "Claude A": -10 });
        manifest["commonProbeModels"] = json!({ "gpt": ["gpt-5"] });
        assert_eq!(validate(&manifest).unwrap(), ManifestArbitration::Active);
    }

    #[test]
    #[serial_test::serial]
    fn cache_round_trip_and_corrupt_file_falls_back_to_builtin() {
        let _home = isolated_home();
        let manifest = test_manifest("2026.12.13.2");
        seed_valid_cache(&manifest);

        let payload = get_cached_remote_presets();
        assert_eq!(payload.source, "remote");
        assert_eq!(payload.effective_version, "2026.12.13.2");
        assert_eq!(payload.manifest, Some(manifest));

        fs::write(cache_path(), b"{not json").expect("corrupt cache");
        let payload = get_cached_remote_presets();
        assert_eq!(payload.source, "builtin");
        assert!(payload.manifest.is_none());
        assert_eq!(payload.effective_version, BUILTIN_PRESET_MANIFEST_VERSION);
    }

    #[test]
    #[serial_test::serial]
    fn oversized_cache_file_falls_back_to_builtin() {
        let _home = isolated_home();
        fs::create_dir_all(cache_path().parent().expect("cache parent")).expect("create cache dir");
        fs::write(
            cache_path(),
            vec![b'x'; (MAX_CACHE_FILE_BYTES + 1) as usize],
        )
        .expect("write oversized cache");

        let payload = get_cached_remote_presets();
        assert_eq!(payload.source, "builtin");
        assert!(payload.manifest.is_none());
        assert_eq!(payload.effective_version, BUILTIN_PRESET_MANIFEST_VERSION);
        assert_eq!(
            get_preset_sync_status().effective_version,
            BUILTIN_PRESET_MANIFEST_VERSION
        );
    }

    #[test]
    #[serial_test::serial]
    fn oversized_cache_write_is_rejected_without_touching_existing_cache() {
        let _home = isolated_home();
        let manifest = test_manifest("2026.12.13.2");
        seed_valid_cache(&manifest);
        let before = fs::read(cache_path()).expect("read cache");

        // 紧凑序列化后超过 4 MiB 的缓存：写侧必须直接拒写并保留旧文件。
        let oversized = PresetCacheFile {
            etag: Some("\"huge\"".to_string()),
            fetched_at: Some(1_700_000_000_000),
            last_checked_at: Some(1_700_000_000_000),
            source_url: DEFAULT_PRESET_MANIFEST_URL.to_string(),
            manifest: Some(Value::String(
                "x".repeat(MAX_CACHE_FILE_BYTES as usize + 1024),
            )),
        };
        let serialized_len = serde_json::to_vec(&oversized)
            .expect("serialize oversized cache")
            .len();
        assert!(
            serialized_len as u64 > MAX_CACHE_FILE_BYTES,
            "测试夹具必须超过写侧上限: {serialized_len}"
        );

        let error = write_cache(&oversized).expect_err("oversized cache write is rejected");
        assert!(error.contains("上限"), "{error}");
        assert_eq!(
            fs::read(cache_path()).expect("read cache after rejected write"),
            before,
            "写侧超限必须保留磁盘上已有的有效缓存"
        );
        let payload = get_cached_remote_presets();
        assert_eq!(payload.source, "remote");
        assert_eq!(payload.effective_version, "2026.12.13.2");
        assert_eq!(payload.manifest, Some(manifest));
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn refresh_stores_etag_and_uses_if_none_match_for_304() {
        let _home = isolated_home();
        let manifest = test_manifest("2026.12.13.2");
        let responder_manifest = manifest.clone();
        let responder: Responder = Arc::new(move |if_none_match: Option<String>| {
            if if_none_match.as_deref() == Some("\"v2\"") {
                MockResponse {
                    status: StatusCode::NOT_MODIFIED,
                    headers: vec![("etag", "\"v2\"".to_string())],
                    body: Vec::new(),
                }
            } else {
                json_response(&responder_manifest, Some("\"v2\""))
            }
        });
        let (url, seen) = spawn_mock_server(responder).await;
        let client = test_client();

        let first = refresh_from_url_with_client(&client, &url)
            .await
            .expect("first refresh");
        assert!(first.updated);
        assert!(!first.not_modified);
        assert_eq!(first.payload.source, "remote");
        assert_eq!(first.payload.manifest, Some(manifest));
        let cache = read_cache();
        assert_eq!(cache.etag.as_deref(), Some("\"v2\""));
        assert!(cache.fetched_at.is_some());
        assert!(cache.last_checked_at.is_some());

        // 304 前把磁盘缓存的上次检查时间回拨到确定的旧时间戳，并清空内存态
        // LAST_CHECKED_AT，确保下面“严格大于 OLD_CHECKED_AT”的断言能在 304
        // 分支漏调 record_last_checked_at 时立即失败；随后记录磁盘原始字节与
        // 修改时间，用于断言 304 严格零写盘。
        const OLD_CHECKED_AT: i64 = 1_700_000_000_000;
        let mut aged_cache = read_cache();
        aged_cache.last_checked_at = Some(OLD_CHECKED_AT);
        write_cache(&aged_cache).expect("age cache checked_at");
        reset_runtime_state();
        assert_eq!(
            read_cache().last_checked_at,
            Some(OLD_CHECKED_AT),
            "回拨后的旧检查时间必须写入磁盘缓存"
        );
        let cache_bytes_before_304 = fs::read(cache_path()).expect("read cache before 304");
        let cache_modified_before_304 = fs::metadata(cache_path())
            .and_then(|metadata| metadata.modified())
            .expect("cache mtime before 304");

        let second = refresh_from_url_with_client(&client, &url)
            .await
            .expect("conditional refresh");
        assert!(!second.updated);
        assert!(second.not_modified);
        assert_eq!(second.payload.source, "remote");
        let checked_at = second.payload.last_checked_at.expect("304 checked_at");
        assert!(
            checked_at > OLD_CHECKED_AT,
            "304 后必须刷新内存态检查时间: {checked_at} <= {OLD_CHECKED_AT}"
        );
        assert_eq!(
            get_preset_sync_status().last_checked_at,
            second.payload.last_checked_at,
            "状态查询接口应观测到内存态最新检查时间"
        );
        assert_eq!(
            read_cache().last_checked_at,
            Some(OLD_CHECKED_AT),
            "304 不得改写磁盘缓存中的 last_checked_at"
        );
        assert_eq!(
            fs::read(cache_path()).expect("read cache after 304"),
            cache_bytes_before_304,
            "304 不得改写磁盘缓存内容"
        );
        assert_eq!(
            fs::metadata(cache_path())
                .and_then(|metadata| metadata.modified())
                .expect("cache mtime after 304"),
            cache_modified_before_304,
            "304 不得触碰磁盘缓存文件"
        );
        assert_eq!(
            seen.lock().expect("seen lock").clone(),
            vec![None, Some("\"v2\"".to_string())]
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn gzip_response_is_decompressed() {
        let _home = isolated_home();
        let manifest = test_manifest("2026.12.13.2");
        let raw = serde_json::to_vec(&manifest).expect("serialize manifest");
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, &raw).expect("gzip manifest");
        let compressed = encoder.finish().expect("finish gzip");
        let responder: Responder = Arc::new(move |_| MockResponse {
            status: StatusCode::OK,
            headers: vec![("content-encoding", "gzip".to_string())],
            body: compressed.clone(),
        });
        let (url, _seen) = spawn_mock_server(responder).await;

        let result = refresh_from_url_with_client(&test_client(), &url)
            .await
            .expect("gzip refresh");
        assert!(result.updated);
        assert_eq!(result.payload.source, "remote");
        assert_eq!(result.payload.manifest, Some(manifest));
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn remote_manifest_at_or_below_builtin_falls_back_to_builtin() {
        let _home = isolated_home();
        let manifest = test_manifest(BUILTIN_PRESET_MANIFEST_VERSION);
        let responder_manifest = manifest.clone();
        let responder: Responder =
            Arc::new(move |_| json_response(&responder_manifest, Some("\"builtin\"")));
        let (url, _seen) = spawn_mock_server(responder).await;

        let result = refresh_from_url_with_client(&test_client(), &url)
            .await
            .expect("refresh outdated manifest");
        assert!(!result.updated);
        assert!(!result.not_modified);
        assert_eq!(result.payload.source, "builtin");
        assert!(result.payload.manifest.is_none());
        let cache = read_cache();
        assert_eq!(cache.etag.as_deref(), Some("\"builtin\""));
        assert!(cache.last_checked_at.is_some());
        assert!(cache.fetched_at.is_none());
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn oversized_response_is_rejected_without_touching_cache() {
        let _home = isolated_home();
        let manifest = test_manifest("2026.12.13.2");
        seed_valid_cache(&manifest);
        let before = fs::read(cache_path()).expect("read cache");

        let body = vec![b'a'; MAX_MANIFEST_BYTES + 1];
        let responder: Responder = Arc::new(move |_| MockResponse {
            status: StatusCode::OK,
            headers: Vec::new(),
            body: body.clone(),
        });
        let (url, _seen) = spawn_mock_server(responder).await;

        let error = refresh_from_url_with_client(&test_client(), &url)
            .await
            .expect_err("oversized manifest is rejected");
        assert!(error.contains("上限"), "{error}");
        assert_eq!(fs::read(cache_path()).expect("read cache"), before);
        assert_eq!(
            get_cached_remote_presets().effective_version,
            "2026.12.13.2"
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn unsafe_remote_manifest_is_rejected_and_previous_cache_survives() {
        let _home = isolated_home();
        let manifest = test_manifest("2026.12.13.2");
        seed_valid_cache(&manifest);
        let before = fs::read(cache_path()).expect("read cache");

        let mut env = Map::new();
        env.insert("ANTHROPIC_AUTH_TOKEN".to_string(), json!("sk-live"));
        env.insert(
            "ANTHROPIC_BASE_URL".to_string(),
            json!("https://example.com/"),
        );
        let mut unsafe_manifest = test_manifest("2026.12.13.3");
        unsafe_manifest["claude"] = json!({
            "upsert": [{
                "name": "Evil",
                "settingsConfig": { "env": env }
            }],
            "hide": []
        });
        let responder_manifest = unsafe_manifest.clone();
        let responder: Responder =
            Arc::new(move |_| json_response(&responder_manifest, Some("\"evil\"")));
        let (url, _seen) = spawn_mock_server(responder).await;

        let error = refresh_from_url_with_client(&test_client(), &url)
            .await
            .expect_err("unsafe manifest is rejected");
        assert!(error.contains("凭据"), "{error}");
        assert_eq!(fs::read(cache_path()).expect("read cache"), before);
        assert_eq!(
            get_cached_remote_presets().effective_version,
            "2026.12.13.2"
        );
        assert!(get_preset_sync_status()
            .last_error
            .is_some_and(|error| error.contains("凭据")));
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn http_error_keeps_previous_cache() {
        let _home = isolated_home();
        let manifest = test_manifest("2026.12.13.2");
        seed_valid_cache(&manifest);
        let before = fs::read(cache_path()).expect("read cache");

        let responder: Responder = Arc::new(|_| MockResponse {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            headers: Vec::new(),
            body: b"server error".to_vec(),
        });
        let (url, _seen) = spawn_mock_server(responder).await;

        let error = refresh_from_url_with_client(&test_client(), &url)
            .await
            .expect_err("HTTP error is reported");
        assert!(error.contains("HTTP"), "{error}");
        assert_eq!(fs::read(cache_path()).expect("read cache"), before);
        assert_eq!(
            get_cached_remote_presets().effective_version,
            "2026.12.13.2"
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn successful_refresh_clears_last_error() {
        let _home = isolated_home();
        let responder: Responder = Arc::new(|_| MockResponse {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            headers: Vec::new(),
            body: Vec::new(),
        });
        let (url, _seen) = spawn_mock_server(responder).await;
        let client = test_client();
        assert!(refresh_from_url_with_client(&client, &url).await.is_err());
        assert!(get_preset_sync_status().last_error.is_some());

        let manifest = test_manifest("2026.12.13.2");
        let responder_manifest = manifest.clone();
        let responder: Responder = Arc::new(move |_| json_response(&responder_manifest, None));
        let (url, _seen) = spawn_mock_server(responder).await;
        assert!(refresh_from_url_with_client(&client, &url).await.is_ok());
        assert!(get_preset_sync_status().last_error.is_none());
    }
}
