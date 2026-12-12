//! 模型级最小推理连通性探测服务
//!
//! 对指定模型列表并发发起最小非流式推理请求（`max_tokens: 16` / `max_output_tokens: 16`），
//! 验证端到端（URL、鉴权、协议格式与模型可用性）连通状态。
//!
//! ## 与故障转移的关系（重要不变量）
//!
//! 本服务 **绝不** 触碰故障转移熔断器，仅作为只读/诊断性探针使用。

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

use crate::proxy::error::{classify_reqwest_error, describe_reqwest_error, NetworkErrorKind};

pub const DEFAULT_PROBE_CONCURRENCY: usize = 4;
pub const MAX_PROBE_CONCURRENCY: usize = 6;
pub const DEFAULT_PROBE_TIMEOUT_SECS: u64 = 15;
pub const MAX_PROBE_TIMEOUT_SECS: u64 = 60;
pub const MAX_PROBE_MODELS: usize = 50;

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

#[derive(Debug, Clone)]
pub struct ModelProbeConfig<'a> {
    pub base_url: &'a str,
    pub api_key: &'a str,
    pub protocol: ProbeProtocol,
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
        ProbeProtocol::OpenAiResponses => {
            if base.ends_with("/responses") {
                return Ok(base.to_string());
            }
            if base.ends_with("/v1") {
                Ok(format!("{base}/responses"))
            } else if is_origin_only_url(base) {
                Ok(format!("{base}/v1/responses"))
            } else {
                Ok(format!("{base}/responses"))
            }
        }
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
    model: &str,
    use_max_completion_tokens: bool,
) -> Value {
    match protocol {
        ProbeProtocol::Anthropic => json!({
            "model": model,
            "max_tokens": 16,
            "messages": [{ "role": "user", "content": "ping" }],
            "stream": false
        }),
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

/// 构造探测请求头。
pub fn build_probe_headers(
    api_key: &str,
    protocol: ProbeProtocol,
    api_key_field: Option<&str>,
    custom_user_agent: Option<&HeaderValue>,
    request_headers: Option<&BTreeMap<String, String>>,
) -> Result<HeaderMap, String> {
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

    if let Some(ua) = custom_user_agent {
        headers.insert(USER_AGENT, ua.clone());
    }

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
            headers.insert(header_name, header_value);
        }
    }

    headers
        .entry(USER_AGENT)
        .or_insert_with(|| HeaderValue::from_static("cc-switch"));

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
    model: &str,
    timeout: Duration,
    known_secrets: &[String],
) -> ModelProbeResult {
    let start = Instant::now();
    let payload = build_probe_payload(protocol, model, false);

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
        let retry_payload = build_probe_payload(protocol, model, true);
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
    let headers = build_probe_headers(
        config.api_key,
        config.protocol,
        config.api_key_field,
        config.custom_user_agent.as_ref(),
        config.request_headers,
    )?;

    // 预检首个模型的 URL 合法性，确保无效 URL 在并发前即快速失败。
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
            probe_single_model(&client, &url, &headers, protocol, &model, timeout, &known_secrets)
                .await
        }
    });

    Ok(futures::future::join_all(futures).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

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
        assert!(build_probe_headers("", ProbeProtocol::OpenAiChat, None, None, None).is_err());

        let anthropic_headers = build_probe_headers(
            "sk-ant-secret",
            ProbeProtocol::Anthropic,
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

        let bearer_headers =
            build_probe_headers("sk-token", ProbeProtocol::Anthropic, None, None, None).unwrap();
        assert_eq!(
            bearer_headers.get("authorization").unwrap(),
            "Bearer sk-token"
        );

        let gemini_headers =
            build_probe_headers("AIza-secret", ProbeProtocol::GeminiNative, None, None, None)
                .unwrap();
        assert_eq!(gemini_headers.get("x-goog-api-key").unwrap(), "AIza-secret");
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
        let results = probe_models(
            ModelProbeConfig {
                base_url: &base_url,
                api_key: "sk-test-secret",
                protocol: ProbeProtocol::OpenAiChat,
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
}
