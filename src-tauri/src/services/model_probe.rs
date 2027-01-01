//! 模型级最小推理连通性探测服务
//!
//! 对指定模型列表并发发起最小非流式推理请求（`max_tokens: 16` / `max_output_tokens: 16`），
//! 验证端到端（URL、鉴权、协议格式与模型可用性）连通状态。
//!
//! ## 与故障转移的关系（重要不变量）
//!
//! 本服务 **绝不** 触碰故障转移熔断器，仅作为只读/诊断性探针使用。

use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE, USER_AGENT,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

use crate::app_config::AppType;
use crate::proxy::error::{classify_reqwest_error, describe_reqwest_error, NetworkErrorKind};
use crate::proxy::forwarder::{CLAUDE_CODE_BETA, CLAUDE_CODE_SYSTEM_IDENTITY};

pub const DEFAULT_PROBE_CONCURRENCY: usize = 4;
pub const MAX_PROBE_CONCURRENCY: usize = 6;
pub const DEFAULT_PROBE_TIMEOUT_SECS: u64 = 15;
pub const MAX_PROBE_TIMEOUT_SECS: u64 = 60;
pub const MAX_PROBE_MODELS: usize = 50;

const DEFAULT_CLAUDE_CODE_VERSION: &str = "2.1.154";
const DEFAULT_CODEX_CLI_VERSION: &str =
    crate::proxy::providers::codex_oauth_auth::CODEX_OAUTH_CLIENT_VERSION;
const DEFAULT_GEMINI_CLI_VERSION: &str = "1.0";
const DEFAULT_AGY_CLI_VERSION: &str = "1.0.0";

const CLI_VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const CLI_VERSION_HIT_TTL: Duration = Duration::from_secs(10 * 60);
const CLI_VERSION_MISS_TTL: Duration = Duration::from_secs(60);

const MAX_REQUEST_HEADERS: usize = 64;
const MAX_HEADER_NAME_BYTES: usize = 256;
const MAX_HEADER_VALUE_BYTES: usize = 16 * 1024;
const ERROR_BODY_MAX_CHARS: usize = 512;
const ERROR_SUMMARY_MAX_CHARS: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeProtocol {
    Anthropic,
    OpenAiChat,
    OpenAiResponses,
    GeminiNative,
}

impl ProbeProtocol {
    pub fn parse(raw: Option<&str>) -> Result<Self, String> {
        let normalized = raw
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("openai_chat")
            .to_ascii_lowercase();
        match normalized.as_str() {
            "anthropic" | "anthropic-messages" | "anthropic_messages" => Ok(Self::Anthropic),
            "openai_chat" | "openai-completions" | "openai_completions" | "chat" => {
                Ok(Self::OpenAiChat)
            }
            "openai_responses" | "openai-responses" | "responses" => Ok(Self::OpenAiResponses),
            "gemini_native" | "google-generative-ai" | "gemini" => Ok(Self::GeminiNative),
            other => Err(format!("Unsupported apiFormat for model probe: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelProbeResult {
    pub model: String,
    pub success: bool,
    pub latency_ms: Option<u64>,
    pub http_status: Option<u16>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<NetworkErrorKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeClientProfile {
    ClaudeCode,
    CodexCli,
    GeminiCli,
    Antigravity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedClientIdentity {
    pub profile: ProbeClientProfile,
    pub version: String,
    pub session_id: Option<String>,
}

/// 根据来源应用、目标协议及 Codex 伪装开关确定探测请求的客户端身份。
pub fn resolve_probe_client_profile(
    app_type: Option<&AppType>,
    protocol: ProbeProtocol,
    impersonate_claude_code: bool,
) -> ProbeClientProfile {
    match app_type {
        Some(AppType::Codex) => {
            if impersonate_claude_code && protocol == ProbeProtocol::Anthropic {
                ProbeClientProfile::ClaudeCode
            } else {
                ProbeClientProfile::CodexCli
            }
        }
        Some(AppType::Claude) | Some(AppType::ClaudeDesktop) => ProbeClientProfile::ClaudeCode,
        Some(AppType::Agy) => ProbeClientProfile::Antigravity,
        Some(AppType::Copilot) | None => match protocol {
            ProbeProtocol::Anthropic => ProbeClientProfile::ClaudeCode,
            ProbeProtocol::GeminiNative => ProbeClientProfile::GeminiCli,
            ProbeProtocol::OpenAiResponses | ProbeProtocol::OpenAiChat => {
                ProbeClientProfile::CodexCli
            }
        },
    }
}

fn profile_tool_and_fallback(profile: ProbeClientProfile) -> (Option<&'static str>, &'static str) {
    match profile {
        ProbeClientProfile::ClaudeCode => (Some("claude"), DEFAULT_CLAUDE_CODE_VERSION),
        ProbeClientProfile::CodexCli => (Some("codex"), DEFAULT_CODEX_CLI_VERSION),
        ProbeClientProfile::GeminiCli => (None, DEFAULT_GEMINI_CLI_VERSION),
        ProbeClientProfile::Antigravity => (Some("agy"), DEFAULT_AGY_CLI_VERSION),
    }
}

fn sanitize_cli_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(char::is_control)
        || !crate::services::provider::codex_official_models::usable_version(trimmed)
        || HeaderValue::from_str(trimmed).is_err()
    {
        return None;
    }
    Some(trimmed.to_string())
}

#[derive(Debug, Clone)]
struct CachedCliVersion {
    version: Option<String>,
    fetched_at: Instant,
}

static CLI_VERSION_CACHE: OnceLock<Mutex<HashMap<&'static str, CachedCliVersion>>> =
    OnceLock::new();

fn cli_version_cache() -> &'static Mutex<HashMap<&'static str, CachedCliVersion>> {
    CLI_VERSION_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lookup_cached_version(
    cache: &Mutex<HashMap<&'static str, CachedCliVersion>>,
    tool: &'static str,
    now: Instant,
) -> Option<Option<String>> {
    let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let entry = guard.get(tool)?;
    let ttl = if entry.version.is_some() {
        CLI_VERSION_HIT_TTL
    } else {
        CLI_VERSION_MISS_TTL
    };
    if now.saturating_duration_since(entry.fetched_at) < ttl {
        Some(entry.version.clone())
    } else {
        None
    }
}

fn store_cached_version(
    cache: &Mutex<HashMap<&'static str, CachedCliVersion>>,
    tool: &'static str,
    detected: Option<String>,
    now: Instant,
) -> Option<String> {
    let sanitized = detected.and_then(|raw| sanitize_cli_version(&raw));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(
        tool,
        CachedCliVersion {
            version: sanitized.clone(),
            fetched_at: now,
        },
    );
    sanitized
}

#[cfg(test)]
fn resolve_cached_version<F>(
    cache: &Mutex<HashMap<&'static str, CachedCliVersion>>,
    tool: &'static str,
    fallback: &'static str,
    now: Instant,
    detector: F,
) -> String
where
    F: FnOnce() -> Option<String>,
{
    if let Some(hit) = lookup_cached_version(cache, tool, now) {
        return hit.unwrap_or_else(|| fallback.to_string());
    }
    let detected = detector();
    store_cached_version(cache, tool, detected, now).unwrap_or_else(|| fallback.to_string())
}

fn detect_cli_version_sync(tool: &str) -> Option<String> {
    if !matches!(tool, "claude" | "codex" | "agy") {
        return None;
    }

    let from_cli = crate::commands::run_detected_tool_command_with_timeout(
        tool,
        &["--version"],
        Some(CLI_VERSION_PROBE_TIMEOUT),
        &[],
        &std::env::temp_dir(),
    )
    .ok()
    .filter(|out| out.status.success())
    .and_then(|out| {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let raw = if stdout.trim().is_empty() {
            String::from_utf8_lossy(&out.stderr).into_owned()
        } else {
            stdout.into_owned()
        };
        let extracted = crate::commands::extract_version(&raw);
        sanitize_cli_version(&extracted)
    });

    if from_cli.is_some() {
        return from_cli;
    }

    if tool == "codex" {
        return crate::codex_config::codex_desktop_cli_versions()
            .into_iter()
            .filter_map(|v| sanitize_cli_version(&v))
            .max_by(|a, b| {
                crate::services::provider::codex_official_models::compare_versions(a, b)
            });
    }

    None
}

/// 解析本机 CLI 版本并生成单批次客户端身份（未安装/失败/超时静默回退内置常量）。
pub async fn resolve_client_identity(profile: ProbeClientProfile) -> ResolvedClientIdentity {
    let (tool_opt, fallback) = profile_tool_and_fallback(profile);
    let version = match tool_opt {
        None => fallback.to_string(),
        Some(tool) => {
            let cache = cli_version_cache();
            if let Some(hit) = lookup_cached_version(cache, tool, Instant::now()) {
                hit.unwrap_or_else(|| fallback.to_string())
            } else {
                match tokio::task::spawn_blocking(move || detect_cli_version_sync(tool)).await {
                    Ok(detected) => store_cached_version(cache, tool, detected, Instant::now())
                        .unwrap_or_else(|| fallback.to_string()),
                    Err(_) => fallback.to_string(),
                }
            }
        }
    };
    let session_id =
        (profile == ProbeClientProfile::CodexCli).then(|| uuid::Uuid::new_v4().to_string());
    ResolvedClientIdentity {
        profile,
        version,
        session_id,
    }
}

#[derive(Debug, Clone)]
pub struct ModelProbeConfig<'a> {
    pub base_url: &'a str,
    pub api_key: &'a str,
    pub protocol: ProbeProtocol,
    pub client_profile: ProbeClientProfile,
    pub is_full_url: bool,
    pub api_key_field: Option<&'a str>,
    pub custom_user_agent: Option<HeaderValue>,
    pub request_headers: Option<&'a BTreeMap<String, String>>,
    pub concurrency: usize,
    pub timeout_secs: u64,
}

/// 判断是否为仅包含 scheme://host[:port]（无路径或仅 `/`）的纯 origin URL。
fn is_origin_only_url(url_trimmed: &str) -> bool {
    url::Url::parse(url_trimmed)
        .map(|parsed| parsed.path().is_empty() || parsed.path() == "/")
        .unwrap_or(false)
}

/// 按协议与 `is_full_url` 构造目标模型的探测请求 URL。
pub fn build_probe_url(
    base_url: &str,
    is_full_url: bool,
    protocol: ProbeProtocol,
    model: &str,
) -> Result<String, String> {
    let raw = base_url.trim();
    if raw.is_empty() {
        return Err("Base URL is required".to_string());
    }
    let parsed = url::Url::parse(raw).map_err(|e| format!("Invalid Base URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!("Unsupported URL scheme: {}", parsed.scheme()));
    }

    if is_full_url {
        return Ok(raw.to_string());
    }

    let base = raw.trim_end_matches('/');
    match protocol {
        ProbeProtocol::Anthropic => {
            if base.ends_with("/messages") {
                return Ok(base.to_string());
            }
            let mut joined = format!("{base}/v1/messages");
            while joined.contains("/v1/v1") {
                joined = joined.replace("/v1/v1", "/v1");
            }
            Ok(joined)
        }
        ProbeProtocol::OpenAiChat => {
            if base.ends_with("/chat/completions") {
                return Ok(base.to_string());
            }
            if base.ends_with("/v1") {
                Ok(format!("{base}/chat/completions"))
            } else if is_origin_only_url(base) {
                Ok(format!("{base}/v1/chat/completions"))
            } else {
                Ok(format!("{base}/chat/completions"))
            }
        }
        ProbeProtocol::OpenAiResponses => Ok(
            crate::proxy::providers::agy::resolve_responses_url(raw, None),
        ),
        ProbeProtocol::GeminiNative => {
            if base.contains(":generateContent") || base.contains(":streamGenerateContent") {
                return Ok(base.to_string());
            }
            let model_path = if model.starts_with("models/") {
                model.to_string()
            } else {
                format!("models/{model}")
            };
            if base.ends_with("/v1beta") || base.ends_with("/v1") {
                Ok(format!("{base}/{model_path}:generateContent"))
            } else {
                Ok(format!("{base}/v1beta/{model_path}:generateContent"))
            }
        }
    }
}

/// 构造最小非流式推理请求体。
pub fn build_probe_payload(
    protocol: ProbeProtocol,
    client_profile: ProbeClientProfile,
    model: &str,
    use_max_completion_tokens: bool,
) -> Value {
    match protocol {
        ProbeProtocol::Anthropic => {
            if client_profile == ProbeClientProfile::ClaudeCode {
                json!({
                    "model": model,
                    "max_tokens": 16,
                    "system": [{ "type": "text", "text": CLAUDE_CODE_SYSTEM_IDENTITY }],
                    "messages": [{ "role": "user", "content": "ping" }],
                    "stream": false
                })
            } else {
                json!({
                    "model": model,
                    "max_tokens": 16,
                    "messages": [{ "role": "user", "content": "ping" }],
                    "stream": false
                })
            }
        }
        ProbeProtocol::OpenAiChat => {
            if use_max_completion_tokens {
                json!({
                    "model": model,
                    "max_completion_tokens": 16,
                    "messages": [{ "role": "user", "content": "ping" }],
                    "stream": false
                })
            } else {
                json!({
                    "model": model,
                    "max_tokens": 16,
                    "messages": [{ "role": "user", "content": "ping" }],
                    "stream": false
                })
            }
        }
        ProbeProtocol::OpenAiResponses => json!({
            "model": model,
            "input": "ping",
            "max_output_tokens": 16,
            "stream": false
        }),
        ProbeProtocol::GeminiNative => json!({
            "contents": [{ "role": "user", "parts": [{ "text": "ping" }] }],
            "generationConfig": { "maxOutputTokens": 16 }
        }),
    }
}

fn apply_client_profile_headers(
    headers: &mut HeaderMap,
    protocol: ProbeProtocol,
    client: &ResolvedClientIdentity,
) {
    let version = sanitize_cli_version(&client.version).unwrap_or_else(|| {
        let (_, fallback) = profile_tool_and_fallback(client.profile);
        fallback.to_string()
    });
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;

    match client.profile {
        ProbeClientProfile::ClaudeCode => {
            if let Ok(ua) = HeaderValue::from_str(&format!("claude-cli/{version} (external, cli)"))
            {
                headers.insert(USER_AGENT, ua);
            }
            if protocol == ProbeProtocol::Anthropic {
                headers.insert(
                    HeaderName::from_static("anthropic-beta"),
                    HeaderValue::from_static(CLAUDE_CODE_BETA),
                );
                headers.insert(
                    HeaderName::from_static("x-app"),
                    HeaderValue::from_static("cli"),
                );
                headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
            }
        }
        ProbeClientProfile::CodexCli => {
            if let Ok(ua) = HeaderValue::from_str(&format!("codex_cli_rs/{version} ({os}; {arch})"))
            {
                headers.insert(USER_AGENT, ua);
            }
            if matches!(
                protocol,
                ProbeProtocol::OpenAiResponses | ProbeProtocol::OpenAiChat
            ) {
                headers.insert(
                    HeaderName::from_static("originator"),
                    HeaderValue::from_static(
                        crate::proxy::providers::codex_oauth_auth::CODEX_OAUTH_ORIGINATOR,
                    ),
                );
                if let Ok(ver_val) = HeaderValue::from_str(&version) {
                    headers.insert(HeaderName::from_static("version"), ver_val);
                }
                if let Some(sid) = client
                    .session_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Ok(sid_val) = HeaderValue::from_str(sid) {
                        headers.insert(HeaderName::from_static("session_id"), sid_val.clone());
                        headers.insert(HeaderName::from_static("x-client-request-id"), sid_val);
                    }
                    if let Ok(window_val) = HeaderValue::from_str(&format!("{sid}:0")) {
                        headers.insert(HeaderName::from_static("x-codex-window-id"), window_val);
                    }
                }
            }
        }
        ProbeClientProfile::GeminiCli => {
            let client_id = format!("GeminiCLI/{version}");
            if let Ok(ua) = HeaderValue::from_str(&client_id) {
                headers.insert(USER_AGENT, ua.clone());
                if protocol == ProbeProtocol::GeminiNative {
                    headers.insert(HeaderName::from_static("x-goog-api-client"), ua);
                }
            }
        }
        ProbeClientProfile::Antigravity => {
            if let Ok(ua) =
                HeaderValue::from_str(&format!("antigravity/{version} ({os}; {arch})"))
            {
                headers.insert(USER_AGENT, ua);
            }
            if protocol == ProbeProtocol::GeminiNative {
                if let Ok(client_val) =
                    HeaderValue::from_str(&format!("GeminiCLI/{DEFAULT_GEMINI_CLI_VERSION}"))
                {
                    headers.insert(HeaderName::from_static("x-goog-api-client"), client_val);
                }
            }
        }
    }
}

fn validate_probe_headers_input(
    api_key: &str,
    request_headers: Option<&BTreeMap<String, String>>,
) -> Result<Vec<(HeaderName, HeaderValue)>, String> {
    let trimmed_key = api_key.trim();
    let custom_count = request_headers.map_or(0, BTreeMap::len);
    if trimmed_key.is_empty() && custom_count == 0 {
        return Err("API Key or request headers are required".to_string());
    }
    if custom_count > MAX_REQUEST_HEADERS {
        return Err(format!(
            "Too many request headers (maximum {MAX_REQUEST_HEADERS})"
        ));
    }

    let mut parsed = Vec::with_capacity(custom_count);
    if let Some(custom) = request_headers {
        for (raw_name, raw_value) in custom {
            let name = raw_name.trim();
            if name.is_empty() || name.len() > MAX_HEADER_NAME_BYTES {
                return Err(format!("Invalid header name: {raw_name}"));
            }
            if raw_value.len() > MAX_HEADER_VALUE_BYTES {
                return Err(format!("Header value is too large: {name}"));
            }
            let header_name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|e| format!("Invalid header name {name}: {e}"))?;
            let header_value = HeaderValue::from_str(raw_value)
                .map_err(|e| format!("Invalid header value for {name}: {e}"))?;
            parsed.push((header_name, header_value));
        }
    }

    Ok(parsed)
}

/// 构造探测请求头。
///
/// 覆盖优先级：`默认客户端伪装头 < custom_user_agent < request_headers`。
pub fn build_probe_headers(
    api_key: &str,
    protocol: ProbeProtocol,
    client: &ResolvedClientIdentity,
    api_key_field: Option<&str>,
    custom_user_agent: Option<&HeaderValue>,
    request_headers: Option<&BTreeMap<String, String>>,
) -> Result<HeaderMap, String> {
    let custom_headers = validate_probe_headers_input(api_key, request_headers)?;
    let trimmed_key = api_key.trim();

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

    if !trimmed_key.is_empty() {
        let (name, value) = match protocol {
            ProbeProtocol::Anthropic => {
                if api_key_field == Some("ANTHROPIC_API_KEY") {
                    (
                        HeaderName::from_static("x-api-key"),
                        HeaderValue::from_str(trimmed_key)
                            .map_err(|e| format!("Invalid API Key header value: {e}"))?,
                    )
                } else {
                    (
                        AUTHORIZATION,
                        HeaderValue::from_str(&format!("Bearer {trimmed_key}"))
                            .map_err(|e| format!("Invalid API Key header value: {e}"))?,
                    )
                }
            }
            ProbeProtocol::GeminiNative => (
                HeaderName::from_static("x-goog-api-key"),
                HeaderValue::from_str(trimmed_key)
                    .map_err(|e| format!("Invalid API Key header value: {e}"))?,
            ),
            ProbeProtocol::OpenAiChat | ProbeProtocol::OpenAiResponses => (
                AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {trimmed_key}"))
                    .map_err(|e| format!("Invalid API Key header value: {e}"))?,
            ),
        };
        headers.insert(name, value);
    }

    if protocol == ProbeProtocol::Anthropic {
        headers.insert(
            HeaderName::from_static("anthropic-version"),
            HeaderValue::from_static("2023-06-01"),
        );
    }

    apply_client_profile_headers(&mut headers, protocol, client);

    if let Some(ua) = custom_user_agent {
        headers.insert(USER_AGENT, ua.clone());
    }

    for (header_name, header_value) in custom_headers {
        headers.insert(header_name, header_value);
    }

    Ok(headers)
}

fn collect_known_secrets(
    api_key: &str,
    request_headers: Option<&BTreeMap<String, String>>,
) -> Vec<String> {
    let mut secrets = Vec::new();
    let trimmed_key = api_key.trim();
    if !trimmed_key.is_empty() {
        secrets.push(trimmed_key.to_string());
    }
    if let Some(headers) = request_headers {
        for (k, v) in headers {
            let trimmed_v = v.trim();
            if trimmed_v.is_empty() {
                continue;
            }
            let key_lower = k.to_ascii_lowercase();
            let sensitive_header = key_lower.contains("key")
                || key_lower.contains("token")
                || key_lower.contains("auth")
                || key_lower.contains("secret");
            if sensitive_header || trimmed_v.chars().count() >= 4 {
                secrets.push(trimmed_v.to_string());
            }
        }
    }
    secrets
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in input.chars().enumerate() {
        if idx >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

pub fn sanitize_error_text(raw: &str, known_secrets: &[String]) -> String {
    let redacted = crate::redact_known_secrets_strict(raw, known_secrets);
    let collapsed = redacted.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, ERROR_SUMMARY_MAX_CHARS)
}

pub fn extract_http_error_summary(status: u16, body: &str, known_secrets: &[String]) -> String {
    let body_trimmed = truncate_chars(body.trim(), ERROR_BODY_MAX_CHARS);
    if body_trimmed.is_empty() {
        return format!("HTTP {status}");
    }

    let extracted = serde_json::from_str::<Value>(&body_trimmed)
        .ok()
        .and_then(|json| {
            json.pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| json.get("message").and_then(Value::as_str))
                .or_else(|| json.get("error").and_then(Value::as_str))
                .or_else(|| json.get("detail").and_then(Value::as_str))
                .map(str::to_string)
        })
        .unwrap_or(body_trimmed);

    let summary = sanitize_error_text(&extracted, known_secrets);
    if summary.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {summary}")
    }
}

fn normalize_models(models: &[String]) -> Result<Vec<String>, String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for raw in models {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            result.push(trimmed.to_string());
        }
    }
    if result.is_empty() {
        return Err("At least one model is required".to_string());
    }
    if result.len() > MAX_PROBE_MODELS {
        return Err(format!(
            "Too many models to probe at once (maximum {MAX_PROBE_MODELS})"
        ));
    }
    Ok(result)
}

fn should_retry_with_max_completion_tokens(
    protocol: ProbeProtocol,
    status: u16,
    body: &str,
) -> bool {
    protocol == ProbeProtocol::OpenAiChat
        && status == 400
        && body.to_ascii_lowercase().contains("max_completion_tokens")
}

async fn probe_single_model(
    client: &Client,
    url: &str,
    headers: &HeaderMap,
    protocol: ProbeProtocol,
    client_profile: ProbeClientProfile,
    model: &str,
    timeout: Duration,
    known_secrets: &[String],
) -> ModelProbeResult {
    let start = Instant::now();
    let payload = build_probe_payload(protocol, client_profile, model, false);

    let first = client
        .post(url)
        .headers(headers.clone())
        .timeout(timeout)
        .json(&payload)
        .send()
        .await;

    let resp = match first {
        Ok(resp) => resp,
        Err(err) => {
            let latency_ms = start.elapsed().as_millis() as u64;
            let kind = classify_reqwest_error(&err);
            let msg = if err.is_timeout() {
                "Request timeout".to_string()
            } else {
                sanitize_error_text(&describe_reqwest_error(err), known_secrets)
            };
            return ModelProbeResult {
                model: model.to_string(),
                success: false,
                latency_ms: Some(latency_ms),
                http_status: None,
                message: msg,
                error_kind: Some(kind),
            };
        }
    };

    let status = resp.status().as_u16();
    if resp.status().is_success() {
        let latency_ms = start.elapsed().as_millis() as u64;
        return ModelProbeResult {
            model: model.to_string(),
            success: true,
            latency_ms: Some(latency_ms),
            http_status: Some(status),
            message: "OK".to_string(),
            error_kind: None,
        };
    }

    let body_text = resp.text().await.unwrap_or_default();
    if should_retry_with_max_completion_tokens(protocol, status, &body_text) {
        let retry_payload = build_probe_payload(protocol, client_profile, model, true);
        let retry = client
            .post(url)
            .headers(headers.clone())
            .timeout(timeout)
            .json(&retry_payload)
            .send()
            .await;
        match retry {
            Ok(retry_resp) => {
                let retry_status = retry_resp.status().as_u16();
                if retry_resp.status().is_success() {
                    let latency_ms = start.elapsed().as_millis() as u64;
                    return ModelProbeResult {
                        model: model.to_string(),
                        success: true,
                        latency_ms: Some(latency_ms),
                        http_status: Some(retry_status),
                        message: "OK".to_string(),
                        error_kind: None,
                    };
                }
                let retry_body = retry_resp.text().await.unwrap_or_default();
                let latency_ms = start.elapsed().as_millis() as u64;
                return ModelProbeResult {
                    model: model.to_string(),
                    success: false,
                    latency_ms: Some(latency_ms),
                    http_status: Some(retry_status),
                    message: extract_http_error_summary(retry_status, &retry_body, known_secrets),
                    error_kind: None,
                };
            }
            Err(err) => {
                let latency_ms = start.elapsed().as_millis() as u64;
                let kind = classify_reqwest_error(&err);
                let msg = if err.is_timeout() {
                    "Request timeout".to_string()
                } else {
                    sanitize_error_text(&describe_reqwest_error(err), known_secrets)
                };
                return ModelProbeResult {
                    model: model.to_string(),
                    success: false,
                    latency_ms: Some(latency_ms),
                    http_status: None,
                    message: msg,
                    error_kind: Some(kind),
                };
            }
        }
    }

    let latency_ms = start.elapsed().as_millis() as u64;
    ModelProbeResult {
        model: model.to_string(),
        success: false,
        latency_ms: Some(latency_ms),
        http_status: Some(status),
        message: extract_http_error_summary(status, &body_text, known_secrets),
        error_kind: None,
    }
}

/// 并发探测多个模型的真实推理连通性。
pub async fn probe_models(
    config: ModelProbeConfig<'_>,
    models: &[String],
) -> Result<Vec<ModelProbeResult>, String> {
    let normalized_models = normalize_models(models)?;
    validate_probe_headers_input(config.api_key, config.request_headers)?;

    // 预检首个模型的 URL 合法性，确保无效参数/URL 在触发 CLI 版本探测和并发前快速失败。
    build_probe_url(
        config.base_url,
        config.is_full_url,
        config.protocol,
        &normalized_models[0],
    )?;

    let client_identity = resolve_client_identity(config.client_profile).await;
    probe_models_with_normalized_models(config, normalized_models, &client_identity).await
}

#[cfg(test)]
pub(crate) async fn probe_models_with_identity(
    config: ModelProbeConfig<'_>,
    models: &[String],
    client_identity: &ResolvedClientIdentity,
) -> Result<Vec<ModelProbeResult>, String> {
    let normalized_models = normalize_models(models)?;
    probe_models_with_normalized_models(config, normalized_models, client_identity).await
}

async fn probe_models_with_normalized_models(
    config: ModelProbeConfig<'_>,
    normalized_models: Vec<String>,
    client_identity: &ResolvedClientIdentity,
) -> Result<Vec<ModelProbeResult>, String> {
    debug_assert_eq!(config.client_profile, client_identity.profile);
    let headers = build_probe_headers(
        config.api_key,
        config.protocol,
        client_identity,
        config.api_key_field,
        config.custom_user_agent.as_ref(),
        config.request_headers,
    )?;

    let first_url = build_probe_url(
        config.base_url,
        config.is_full_url,
        config.protocol,
        &normalized_models[0],
    )?;

    let client = crate::proxy::http_client::get_for_url(&first_url);
    let concurrency = config.concurrency.clamp(1, MAX_PROBE_CONCURRENCY);
    let timeout = Duration::from_secs(config.timeout_secs.clamp(1, MAX_PROBE_TIMEOUT_SECS));
    let known_secrets = Arc::new(collect_known_secrets(config.api_key, config.request_headers));
    let semaphore = Arc::new(Semaphore::new(concurrency));
    let headers = Arc::new(headers);
    let client_profile = client_identity.profile;

    let futures = normalized_models.into_iter().map(|model| {
        let client = client.clone();
        let headers = Arc::clone(&headers);
        let semaphore = Arc::clone(&semaphore);
        let known_secrets = Arc::clone(&known_secrets);
        let base_url = config.base_url.to_string();
        let is_full_url = config.is_full_url;
        let protocol = config.protocol;
        async move {
            let _permit = semaphore.acquire_owned().await.ok();
            let url = match build_probe_url(&base_url, is_full_url, protocol, &model) {
                Ok(u) => u,
                Err(e) => {
                    return ModelProbeResult {
                        model,
                        success: false,
                        latency_ms: None,
                        http_status: None,
                        message: e,
                        error_kind: None,
                    };
                }
            };
            probe_single_model(
                &client,
                &url,
                &headers,
                protocol,
                client_profile,
                &model,
                timeout,
                &known_secrets,
            )
            .await
        }
    });

    Ok(futures::future::join_all(futures).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::State,
        http::{HeaderMap as AxumHeaderMap, StatusCode},
        routing::post,
        Json, Router,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    fn test_identity(
        profile: ProbeClientProfile,
        version: &str,
        session_id: Option<&str>,
    ) -> ResolvedClientIdentity {
        ResolvedClientIdentity {
            profile,
            version: version.to_string(),
            session_id: session_id.map(str::to_string),
        }
    }

    #[test]
    fn build_probe_url_handles_all_four_protocols_and_full_url() {
        assert_eq!(
            build_probe_url("https://api.anthropic.com", false, ProbeProtocol::Anthropic, "claude-sonnet-4").unwrap(),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            build_probe_url("https://relay.example.com/v1", false, ProbeProtocol::Anthropic, "claude-sonnet-4").unwrap(),
            "https://relay.example.com/v1/messages"
        );
        assert_eq!(
            build_probe_url("https://api.openai.com", false, ProbeProtocol::OpenAiChat, "gpt-5").unwrap(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            build_probe_url("https://api.openai.com/v1", false, ProbeProtocol::OpenAiChat, "gpt-5").unwrap(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            build_probe_url("https://ag.fbox360.com/v1/codex", false, ProbeProtocol::OpenAiResponses, "gpt-6.3-astra").unwrap(),
            "https://ag.fbox360.com/v1/codex/responses"
        );
        assert_eq!(
            build_probe_url("https://ag.fbox360.com/v1/responses", true, ProbeProtocol::OpenAiResponses, "gpt-6.3-astra").unwrap(),
            "https://ag.fbox360.com/v1/responses"
        );
        assert_eq!(
            build_probe_url("https://generativelanguage.googleapis.com", false, ProbeProtocol::GeminiNative, "gemini-2.5-pro").unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
        );
        assert_eq!(
            build_probe_url("https://generativelanguage.googleapis.com/v1beta", false, ProbeProtocol::GeminiNative, "models/gemini-2.5-pro").unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
        );
    }

    #[test]
    fn build_probe_headers_sets_protocol_auth_and_rejects_empty() {
        let codex_id = test_identity(ProbeClientProfile::CodexCli, "0.180.0", Some("sid-1"));
        let claude_id = test_identity(ProbeClientProfile::ClaudeCode, "2.1.200", None);
        let gemini_id = test_identity(ProbeClientProfile::GeminiCli, "1.0", None);

        assert!(
            build_probe_headers("", ProbeProtocol::OpenAiChat, &codex_id, None, None, None)
                .is_err()
        );

        let anthropic_headers = build_probe_headers(
            "sk-ant-secret",
            ProbeProtocol::Anthropic,
            &claude_id,
            Some("ANTHROPIC_API_KEY"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(anthropic_headers.get("x-api-key").unwrap(), "sk-ant-secret");
        assert_eq!(
            anthropic_headers.get("anthropic-version").unwrap(),
            "2023-06-01"
        );

        let bearer_headers = build_probe_headers(
            "sk-token",
            ProbeProtocol::Anthropic,
            &claude_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            bearer_headers.get("authorization").unwrap(),
            "Bearer sk-token"
        );

        let gemini_headers = build_probe_headers(
            "AIza-secret",
            ProbeProtocol::GeminiNative,
            &gemini_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(gemini_headers.get("x-goog-api-key").unwrap(), "AIza-secret");
    }

    #[test]
    fn resolve_probe_client_profile_maps_apps_and_impersonation_flags() {
        assert_eq!(
            resolve_probe_client_profile(Some(&AppType::Claude), ProbeProtocol::Anthropic, false),
            ProbeClientProfile::ClaudeCode
        );
        assert_eq!(
            resolve_probe_client_profile(
                Some(&AppType::ClaudeDesktop),
                ProbeProtocol::OpenAiChat,
                false
            ),
            ProbeClientProfile::ClaudeCode
        );
        assert_eq!(
            resolve_probe_client_profile(
                Some(&AppType::Codex),
                ProbeProtocol::OpenAiResponses,
                true
            ),
            ProbeClientProfile::CodexCli
        );
        assert_eq!(
            resolve_probe_client_profile(Some(&AppType::Codex), ProbeProtocol::Anthropic, false),
            ProbeClientProfile::CodexCli
        );
        assert_eq!(
            resolve_probe_client_profile(Some(&AppType::Codex), ProbeProtocol::Anthropic, true),
            ProbeClientProfile::ClaudeCode
        );
        assert_eq!(
            resolve_probe_client_profile(Some(&AppType::Agy), ProbeProtocol::GeminiNative, false),
            ProbeClientProfile::Antigravity
        );
        assert_eq!(
            resolve_probe_client_profile(Some(&AppType::Agy), ProbeProtocol::OpenAiChat, false),
            ProbeClientProfile::Antigravity
        );
        assert_eq!(
            resolve_probe_client_profile(None, ProbeProtocol::Anthropic, false),
            ProbeClientProfile::ClaudeCode
        );
        assert_eq!(
            resolve_probe_client_profile(None, ProbeProtocol::GeminiNative, false),
            ProbeClientProfile::GeminiCli
        );
        assert_eq!(
            resolve_probe_client_profile(None, ProbeProtocol::OpenAiChat, false),
            ProbeClientProfile::CodexCli
        );
        assert_eq!(
            resolve_probe_client_profile(Some(&AppType::Copilot), ProbeProtocol::OpenAiChat, false),
            ProbeClientProfile::CodexCli
        );
    }

    #[test]
    fn sanitize_cli_version_trims_valid_and_rejects_unsafe_values() {
        assert_eq!(sanitize_cli_version("  2.1.200\r\n").as_deref(), Some("2.1.200"));
        assert_eq!(sanitize_cli_version("1.0").as_deref(), Some("1.0"));
        assert_eq!(sanitize_cli_version(""), None);
        assert_eq!(sanitize_cli_version("0.0.0"), None);
        assert_eq!(sanitize_cli_version("1.2.3-alpha\r\nX-Evil: 1"), None);
        assert_eq!(sanitize_cli_version("1.2.3\u{0000}"), None);
        let overlong = format!("1.2.{}", "3".repeat(70));
        assert_eq!(sanitize_cli_version(&overlong), None);
    }

    #[test]
    fn resolve_cached_version_honors_hit_and_miss_ttls_and_fallbacks() {
        let cache = Mutex::new(HashMap::new());
        let t0 = Instant::now();
        let mut calls = 0;

        // 首次成功探测并命中 10 分钟缓存
        let v1 = resolve_cached_version(&cache, "claude", DEFAULT_CLAUDE_CODE_VERSION, t0, || {
            calls += 1;
            Some("  2.1.210\n".to_string())
        });
        assert_eq!(v1, "2.1.210");
        assert_eq!(calls, 1);

        let v2 = resolve_cached_version(
            &cache,
            "claude",
            DEFAULT_CLAUDE_CODE_VERSION,
            t0 + Duration::from_secs(60),
            || {
                calls += 1;
                Some("2.9.9".to_string())
            },
        );
        assert_eq!(v2, "2.1.210");
        assert_eq!(calls, 1);

        // 超过命中 TTL 后刷新；非法版本（含 CRLF）被拒绝并回退内置常量
        let v3 = resolve_cached_version(
            &cache,
            "claude",
            DEFAULT_CLAUDE_CODE_VERSION,
            t0 + CLI_VERSION_HIT_TTL + Duration::from_secs(1),
            || {
                calls += 1;
                Some("2.2.0-beta\r\nX-Bad: 1".to_string())
            },
        );
        assert_eq!(v3, DEFAULT_CLAUDE_CODE_VERSION);
        assert_eq!(calls, 2);

        // 失败缓存 1 分钟内不重复探测
        let t1 = t0 + CLI_VERSION_HIT_TTL + Duration::from_secs(30);
        let v4 = resolve_cached_version(&cache, "claude", DEFAULT_CLAUDE_CODE_VERSION, t1, || {
            calls += 1;
            Some("2.3.0".to_string())
        });
        assert_eq!(v4, DEFAULT_CLAUDE_CODE_VERSION);
        assert_eq!(calls, 2);

        // 超过失败 TTL 后重新探测并恢复新版本
        let t2 = t0 + CLI_VERSION_HIT_TTL + CLI_VERSION_MISS_TTL + Duration::from_secs(2);
        let v5 = resolve_cached_version(&cache, "claude", DEFAULT_CLAUDE_CODE_VERSION, t2, || {
            calls += 1;
            Some("2.3.0".to_string())
        });
        assert_eq!(v5, "2.3.0");
        assert_eq!(calls, 3);
    }

    #[test]
    fn build_probe_headers_and_payload_follow_profile_protocol_matrix_and_overrides() {
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;

        // ClaudeCode + Anthropic
        let claude_id = test_identity(ProbeClientProfile::ClaudeCode, "2.1.200", None);
        let h_claude_ant = build_probe_headers(
            "sk-ant",
            ProbeProtocol::Anthropic,
            &claude_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            h_claude_ant.get(USER_AGENT).unwrap(),
            "claude-cli/2.1.200 (external, cli)"
        );
        assert_eq!(h_claude_ant.get("anthropic-beta").unwrap(), CLAUDE_CODE_BETA);
        assert_eq!(h_claude_ant.get("x-app").unwrap(), "cli");
        assert_eq!(h_claude_ant.get("anthropic-version").unwrap(), "2023-06-01");
        assert_eq!(h_claude_ant.get(ACCEPT).unwrap(), "application/json");
        let p_claude_ant = build_probe_payload(
            ProbeProtocol::Anthropic,
            ProbeClientProfile::ClaudeCode,
            "claude-sonnet-4",
            false,
        );
        assert_eq!(
            p_claude_ant.pointer("/system/0/text").and_then(Value::as_str),
            Some(CLAUDE_CODE_SYSTEM_IDENTITY)
        );
        assert_eq!(
            p_claude_ant.pointer("/system/0/type").and_then(Value::as_str),
            Some("text")
        );

        // ClaudeCode + OpenAiChat：不注入 Anthropic 专属头与 system
        let h_claude_chat = build_probe_headers(
            "sk-chat",
            ProbeProtocol::OpenAiChat,
            &claude_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            h_claude_chat.get(USER_AGENT).unwrap(),
            "claude-cli/2.1.200 (external, cli)"
        );
        assert!(h_claude_chat.get("anthropic-beta").is_none());
        assert!(h_claude_chat.get("anthropic-version").is_none());
        assert!(h_claude_chat.get("x-app").is_none());
        assert!(h_claude_chat.get(ACCEPT).is_none());
        let p_claude_chat = build_probe_payload(
            ProbeProtocol::OpenAiChat,
            ProbeClientProfile::ClaudeCode,
            "gpt-5",
            false,
        );
        assert!(p_claude_chat.get("system").is_none());

        // CodexCli + OpenAiResponses
        let codex_id = test_identity(ProbeClientProfile::CodexCli, "0.180.1", Some("uuid-123"));
        let h_codex_resp = build_probe_headers(
            "sk-codex",
            ProbeProtocol::OpenAiResponses,
            &codex_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            h_codex_resp.get(USER_AGENT).unwrap(),
            format!("codex_cli_rs/0.180.1 ({os}; {arch})").as_str()
        );
        assert_eq!(h_codex_resp.get("originator").unwrap(), "codex_cli_rs");
        assert_eq!(h_codex_resp.get("version").unwrap(), "0.180.1");
        assert_eq!(h_codex_resp.get("session_id").unwrap(), "uuid-123");
        assert_eq!(h_codex_resp.get("x-client-request-id").unwrap(), "uuid-123");
        assert_eq!(h_codex_resp.get("x-codex-window-id").unwrap(), "uuid-123:0");

        // CodexCli + Anthropic（impersonate 关闭）：不注入 Codex 指纹头与 system
        let h_codex_ant = build_probe_headers(
            "sk-codex",
            ProbeProtocol::Anthropic,
            &codex_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            h_codex_ant.get(USER_AGENT).unwrap(),
            format!("codex_cli_rs/0.180.1 ({os}; {arch})").as_str()
        );
        assert!(h_codex_ant.get("originator").is_none());
        assert!(h_codex_ant.get("version").is_none());
        assert!(h_codex_ant.get("session_id").is_none());
        assert!(h_codex_ant.get("x-client-request-id").is_none());
        assert!(h_codex_ant.get("x-codex-window-id").is_none());
        assert!(h_codex_ant.get("anthropic-beta").is_none());
        assert!(h_codex_ant.get("x-app").is_none());
        let p_codex_ant = build_probe_payload(
            ProbeProtocol::Anthropic,
            ProbeClientProfile::CodexCli,
            "claude-sonnet-4",
            false,
        );
        assert!(p_codex_ant.get("system").is_none());

        // GeminiCli + GeminiNative / OpenAiChat
        let gemini_id = test_identity(ProbeClientProfile::GeminiCli, "1.0", None);
        let h_gemini_native = build_probe_headers(
            "AIza-1",
            ProbeProtocol::GeminiNative,
            &gemini_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(h_gemini_native.get(USER_AGENT).unwrap(), "GeminiCLI/1.0");
        assert_eq!(
            h_gemini_native.get("x-goog-api-client").unwrap(),
            "GeminiCLI/1.0"
        );
        let h_gemini_chat = build_probe_headers(
            "AIza-1",
            ProbeProtocol::OpenAiChat,
            &gemini_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert!(h_gemini_chat.get("x-goog-api-client").is_none());

        // Antigravity + GeminiNative / OpenAiChat / OpenAiResponses
        let agy_id = test_identity(ProbeClientProfile::Antigravity, "1.2.3", None);
        let h_agy_native = build_probe_headers(
            "AIza-2",
            ProbeProtocol::GeminiNative,
            &agy_id,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            h_agy_native.get(USER_AGENT).unwrap(),
            format!("antigravity/1.2.3 ({os}; {arch})").as_str()
        );
        assert_eq!(
            h_agy_native.get("x-goog-api-client").unwrap(),
            "GeminiCLI/1.0"
        );
        for proto in [ProbeProtocol::OpenAiChat, ProbeProtocol::OpenAiResponses] {
            let h_agy_oai =
                build_probe_headers("sk-agy", proto, &agy_id, None, None, None).unwrap();
            assert_eq!(
                h_agy_oai.get(USER_AGENT).unwrap(),
                format!("antigravity/1.2.3 ({os}; {arch})").as_str()
            );
            assert!(h_agy_oai.get("x-goog-api-client").is_none());
            assert!(h_agy_oai.get("anthropic-beta").is_none());
            assert!(h_agy_oai.get("anthropic-version").is_none());
        }

        // 自定义覆盖优先级：默认伪装 < custom_user_agent < request_headers
        let custom_ua = HeaderValue::from_static("custom-agent/9.0");
        let h_custom_ua = build_probe_headers(
            "sk-ant",
            ProbeProtocol::Anthropic,
            &claude_id,
            None,
            Some(&custom_ua),
            None,
        )
        .unwrap();
        assert_eq!(h_custom_ua.get(USER_AGENT).unwrap(), "custom-agent/9.0");

        let mut custom_headers = BTreeMap::new();
        custom_headers.insert("User-Agent".to_string(), "override-agent/10.0".to_string());
        custom_headers.insert("anthropic-beta".to_string(), "custom-beta".to_string());
        custom_headers.insert("x-app".to_string(), "desktop".to_string());
        custom_headers.insert("Accept".to_string(), "text/plain".to_string());
        let h_override = build_probe_headers(
            "sk-ant",
            ProbeProtocol::Anthropic,
            &claude_id,
            None,
            Some(&custom_ua),
            Some(&custom_headers),
        )
        .unwrap();
        assert_eq!(h_override.get(USER_AGENT).unwrap(), "override-agent/10.0");
        assert_eq!(h_override.get("anthropic-beta").unwrap(), "custom-beta");
        assert_eq!(h_override.get("x-app").unwrap(), "desktop");
        assert_eq!(h_override.get(ACCEPT).unwrap(), "text/plain");
    }

    #[test]
    fn error_summary_redacts_api_key_and_sensitive_headers() {
        let mut custom = BTreeMap::new();
        custom.insert("X-Custom-Token".to_string(), "hdr-secret-999".to_string());
        let secrets = collect_known_secrets("sk-live-123456", Some(&custom));

        let summary = extract_http_error_summary(
            401,
            r#"{"error":{"message":"Invalid key sk-live-123456 with hdr-secret-999"}}"#,
            &secrets,
        );
        assert_eq!(
            summary,
            "HTTP 401: Invalid key [REDACTED] with [REDACTED]"
        );
        assert!(!summary.contains("sk-live-123456"));
        assert!(!summary.contains("hdr-secret-999"));
    }

    #[test]
    fn normalize_models_deduplicates_and_enforces_limit() {
        let list = vec![" a ".into(), "b".into(), "a".into(), "".into()];
        assert_eq!(normalize_models(&list).unwrap(), vec!["a", "b"]);

        let too_many = (0..=MAX_PROBE_MODELS)
            .map(|i| format!("model-{i}"))
            .collect::<Vec<_>>();
        assert!(normalize_models(&too_many).is_err());
    }

    #[tokio::test]
    async fn probe_models_retries_openai_chat_with_max_completion_tokens_and_preserves_order() {
        let calls = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/v1/chat/completions",
                post(
                    |State(counter): State<Arc<AtomicUsize>>, Json(body): Json<Value>| async move {
                        counter.fetch_add(1, Ordering::SeqCst);
                        let model = body.get("model").and_then(Value::as_str).unwrap_or("");
                        if model == "o3-mini" {
                            if body.get("max_tokens").is_some() {
                                return (
                                    StatusCode::BAD_REQUEST,
                                    Json(json!({
                                        "error": {
                                            "message": "Unsupported parameter: 'max_tokens'. Use 'max_completion_tokens' instead."
                                        }
                                    })),
                                );
                            }
                            if body.get("max_completion_tokens").and_then(Value::as_u64) == Some(16)
                            {
                                return (StatusCode::OK, Json(json!({ "id": "ok" })));
                            }
                        }
                        if model == "bad-model" {
                            return (
                                StatusCode::NOT_FOUND,
                                Json(json!({
                                    "error": { "message": "model bad-model not found for sk-test-secret" }
                                })),
                            );
                        }
                        (StatusCode::OK, Json(json!({ "id": "ok" })))
                    },
                ),
            )
            .with_state(Arc::clone(&calls));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let base_url = format!("http://{addr}");
        let codex_identity =
            test_identity(ProbeClientProfile::CodexCli, "0.180.0", Some("test-sid-retry"));
        let results = probe_models_with_identity(
            ModelProbeConfig {
                base_url: &base_url,
                api_key: "sk-test-secret",
                protocol: ProbeProtocol::OpenAiChat,
                client_profile: ProbeClientProfile::CodexCli,
                is_full_url: false,
                api_key_field: None,
                custom_user_agent: None,
                request_headers: None,
                concurrency: 4,
                timeout_secs: 5,
            },
            &[
                "gpt-4o".to_string(),
                "o3-mini".to_string(),
                "bad-model".to_string(),
            ],
            &codex_identity,
        )
        .await
        .unwrap();

        assert_eq!(results.len(), 3);
        assert_eq!(results[0].model, "gpt-4o");
        assert!(results[0].success);
        assert_eq!(results[1].model, "o3-mini");
        assert!(results[1].success);
        assert_eq!(results[2].model, "bad-model");
        assert!(!results[2].success);
        assert_eq!(results[2].http_status, Some(404));
        assert!(results[2].message.contains("[REDACTED]"));
        assert!(!results[2].message.contains("sk-test-secret"));
        // 1 (gpt-4o) + 2 (o3-mini retry) + 1 (bad-model) = 4
        assert_eq!(calls.load(Ordering::SeqCst), 4);

        server.abort();
    }

    #[tokio::test]
    async fn probe_models_sends_spoofed_headers_and_claude_system_identity_over_loopback() {
        type Captured = Arc<Mutex<Vec<(String, AxumHeaderMap, Value)>>>;
        let captured: Captured = Arc::new(Mutex::new(Vec::new()));

        let capture_handler = |State(store): State<Captured>,
                               path: axum::extract::OriginalUri,
                               headers: AxumHeaderMap,
                               Json(body): Json<Value>| async move {
            store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((path.path().to_string(), headers, body));
            (StatusCode::OK, Json(json!({ "id": "ok" })))
        };

        let app = Router::new()
            .route("/v1/messages", post(capture_handler))
            .route("/v1/responses", post(capture_handler))
            .route("/v1/chat/completions", post(capture_handler))
            .route(
                "/v1beta/models/gemini-2.5-pro:generateContent",
                post(capture_handler),
            )
            .with_state(Arc::clone(&captured));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let base_url = format!("http://{addr}");
        let claude_identity = test_identity(ProbeClientProfile::ClaudeCode, "2.1.200", None);
        let codex_identity =
            test_identity(ProbeClientProfile::CodexCli, "0.180.1", Some("test-sid-wire"));
        let gemini_identity =
            test_identity(ProbeClientProfile::GeminiCli, DEFAULT_GEMINI_CLI_VERSION, None);
        let agy_identity = test_identity(ProbeClientProfile::Antigravity, "1.2.3", None);

        // 1. ClaudeCode + Anthropic
        let res = probe_models_with_identity(
            ModelProbeConfig {
                base_url: &base_url,
                api_key: "sk-ant-wire",
                protocol: ProbeProtocol::Anthropic,
                client_profile: ProbeClientProfile::ClaudeCode,
                is_full_url: false,
                api_key_field: Some("ANTHROPIC_API_KEY"),
                custom_user_agent: None,
                request_headers: None,
                concurrency: 2,
                timeout_secs: 5,
            },
            &["claude-sonnet-4".to_string()],
            &claude_identity,
        )
        .await
        .unwrap();
        assert!(res[0].success);

        // 2. CodexCli + OpenAiResponses
        let res = probe_models_with_identity(
            ModelProbeConfig {
                base_url: &base_url,
                api_key: "sk-codex-wire",
                protocol: ProbeProtocol::OpenAiResponses,
                client_profile: ProbeClientProfile::CodexCli,
                is_full_url: false,
                api_key_field: None,
                custom_user_agent: None,
                request_headers: None,
                concurrency: 2,
                timeout_secs: 5,
            },
            &["gpt-5".to_string()],
            &codex_identity,
        )
        .await
        .unwrap();
        assert!(res[0].success);

        // 3. GeminiCli + GeminiNative
        let res = probe_models_with_identity(
            ModelProbeConfig {
                base_url: &base_url,
                api_key: "AIza-wire",
                protocol: ProbeProtocol::GeminiNative,
                client_profile: ProbeClientProfile::GeminiCli,
                is_full_url: false,
                api_key_field: None,
                custom_user_agent: None,
                request_headers: None,
                concurrency: 2,
                timeout_secs: 5,
            },
            &["gemini-2.5-pro".to_string()],
            &gemini_identity,
        )
        .await
        .unwrap();
        assert!(res[0].success);

        // 4. Antigravity + OpenAiChat
        let res = probe_models_with_identity(
            ModelProbeConfig {
                base_url: &base_url,
                api_key: "sk-agy-wire",
                protocol: ProbeProtocol::OpenAiChat,
                client_profile: ProbeClientProfile::Antigravity,
                is_full_url: false,
                api_key_field: None,
                custom_user_agent: None,
                request_headers: None,
                concurrency: 2,
                timeout_secs: 5,
            },
            &["gpt-4o".to_string()],
            &agy_identity,
        )
        .await
        .unwrap();
        assert!(res[0].success);

        let entries = captured.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(entries.len(), 4);

        // 核对 ClaudeCode + Anthropic 抓包请求头与请求体
        let (_, ref h0, ref b0) = entries[0];
        let ua0 = h0.get(USER_AGENT).unwrap().to_str().unwrap();
        assert_eq!(ua0, "claude-cli/2.1.200 (external, cli)");
        assert_eq!(h0.get("anthropic-beta").unwrap(), CLAUDE_CODE_BETA);
        assert_eq!(h0.get("x-app").unwrap(), "cli");
        assert_eq!(h0.get("anthropic-version").unwrap(), "2023-06-01");
        assert_eq!(h0.get(ACCEPT).unwrap(), "application/json");
        assert_eq!(
            b0.pointer("/system/0/text").and_then(Value::as_str),
            Some(CLAUDE_CODE_SYSTEM_IDENTITY)
        );

        // 核对 CodexCli + OpenAiResponses 抓包请求头与请求体
        let (_, ref h1, ref b1) = entries[1];
        let ua1 = h1.get(USER_AGENT).unwrap().to_str().unwrap();
        assert!(ua1.starts_with("codex_cli_rs/0.180.1 "));
        assert_eq!(h1.get("originator").unwrap(), "codex_cli_rs");
        assert_eq!(h1.get("version").unwrap(), "0.180.1");
        let sid = h1.get("session_id").unwrap().to_str().unwrap();
        assert_eq!(sid, "test-sid-wire");
        assert!(!sid.contains("sk-codex-wire"));
        assert_eq!(h1.get("x-client-request-id").unwrap(), sid);
        assert_eq!(
            h1.get("x-codex-window-id").unwrap().to_str().unwrap(),
            format!("{sid}:0")
        );
        assert!(b1.get("system").is_none());

        // 核对 GeminiCli + GeminiNative 抓包请求头与请求体
        let (_, ref h2, ref b2) = entries[2];
        assert_eq!(h2.get(USER_AGENT).unwrap(), "GeminiCLI/1.0");
        assert_eq!(h2.get("x-goog-api-client").unwrap(), "GeminiCLI/1.0");
        assert!(b2.get("system").is_none());

        // 核对 Antigravity + OpenAiChat 抓包请求头与请求体
        let (_, ref h3, ref b3) = entries[3];
        assert!(h3
            .get(USER_AGENT)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("antigravity/1.2.3 "));
        assert!(h3.get("x-goog-api-client").is_none());
        assert!(h3.get("anthropic-beta").is_none());
        assert!(b3.get("system").is_none());

        server.abort();
    }

    #[tokio::test]
    async fn validate_probe_headers_input_and_probe_models_fail_fast_on_invalid_headers() {
        assert!(validate_probe_headers_input("", None).is_err());

        let mut too_many = BTreeMap::new();
        for i in 0..=MAX_REQUEST_HEADERS {
            too_many.insert(format!("X-H-{i}"), "v".to_string());
        }
        assert!(validate_probe_headers_input("sk-test", Some(&too_many)).is_err());

        let mut bad_name = BTreeMap::new();
        bad_name.insert("Bad Name".to_string(), "v".to_string());
        assert!(validate_probe_headers_input("sk-test", Some(&bad_name)).is_err());

        let mut bad_val = BTreeMap::new();
        bad_val.insert("X-Test".to_string(), "bad\r\nvalue".to_string());
        assert!(validate_probe_headers_input("sk-test", Some(&bad_val)).is_err());

        let mut oversized_val = BTreeMap::new();
        oversized_val.insert("X-Test".to_string(), "a".repeat(MAX_HEADER_VALUE_BYTES + 1));
        assert!(validate_probe_headers_input("sk-test", Some(&oversized_val)).is_err());

        // 在触发 CLI 版本探测前即因非法自定义头快速失败
        let err = probe_models(
            ModelProbeConfig {
                base_url: "http://127.0.0.1:9",
                api_key: "sk-test",
                protocol: ProbeProtocol::OpenAiChat,
                client_profile: ProbeClientProfile::CodexCli,
                is_full_url: false,
                api_key_field: None,
                custom_user_agent: None,
                request_headers: Some(&bad_name),
                concurrency: 1,
                timeout_secs: 1,
            },
            &["gpt-4o".to_string()],
        )
        .await
        .unwrap_err();
        assert!(err.contains("Invalid header name"));
    }
}
