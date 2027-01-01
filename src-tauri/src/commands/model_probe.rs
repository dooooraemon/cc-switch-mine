//! 模型连通性探测命令
//!
//! 提供两个 Tauri 命令：
//! - `probe_models_for_config`：供编辑页草稿实时探测（不依赖数据库）
//! - `probe_provider_models`：供卡片列表按 `(appType, providerId)` 从数据库读取已保存配置探测
//!
//! 本命令仅做只读诊断探测，绝不触碰故障转移熔断器，并拒绝官方卡与 OAuth 托管卡。

use crate::app_config::AppType;
use crate::error::AppError;
use crate::live::project::agy::{
    row_upstream_api_format, row_wire_protocol, UPSTREAM_API_FORMAT_RESPONSES, WIRE_OPENAI,
};
use crate::provider::{AuthBindingSource, Provider};
use crate::proxy::providers::{
    get_adapter, get_claude_api_format, should_convert_codex_responses_to_anthropic,
    should_convert_codex_responses_to_chat, ClaudeAdapter, CodexAdapter, ProviderAdapter,
};
use crate::services::model_probe::{
    self, ModelProbeConfig, ModelProbeResult, ProbeProtocol, DEFAULT_PROBE_CONCURRENCY,
    DEFAULT_PROBE_TIMEOUT_SECS,
};
use crate::store::AppState;
use std::collections::BTreeMap;
use tauri::State;

const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";

#[allow(clippy::too_many_arguments)]
#[tauri::command(rename_all = "camelCase")]
pub async fn probe_models_for_config(
    base_url: String,
    api_key: String,
    models: Vec<String>,
    app_type: Option<String>,
    impersonate_claude_code: Option<bool>,
    api_format: Option<String>,
    is_full_url: Option<bool>,
    api_key_field: Option<String>,
    custom_user_agent: Option<String>,
    request_headers: Option<BTreeMap<String, String>>,
    concurrency: Option<usize>,
    timeout_secs: Option<u64>,
) -> Result<Vec<ModelProbeResult>, String> {
    let protocol = ProbeProtocol::parse(api_format.as_deref())?;
    let parsed_app_type = parse_optional_app_type(app_type.as_deref())?;
    let client_profile = model_probe::resolve_probe_client_profile(
        parsed_app_type.as_ref(),
        protocol,
        impersonate_claude_code.unwrap_or(false),
    );
    let user_agent = crate::provider::parse_custom_user_agent(custom_user_agent.as_deref())
        .ok()
        .flatten();
    model_probe::probe_models(
        ModelProbeConfig {
            base_url: &base_url,
            api_key: &api_key,
            protocol,
            client_profile,
            is_full_url: is_full_url.unwrap_or(false),
            api_key_field: api_key_field.as_deref(),
            custom_user_agent: user_agent,
            request_headers: request_headers.as_ref(),
            concurrency: concurrency.unwrap_or(DEFAULT_PROBE_CONCURRENCY),
            timeout_secs: timeout_secs.unwrap_or(DEFAULT_PROBE_TIMEOUT_SECS),
        },
        &models,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command(rename_all = "camelCase")]
pub async fn probe_provider_models(
    state: State<'_, AppState>,
    app_type: String,
    provider_id: String,
    models: Vec<String>,
    concurrency: Option<usize>,
    timeout_secs: Option<u64>,
) -> Result<Vec<ModelProbeResult>, String> {
    let app_type: AppType = app_type.parse().map_err(|e: AppError| e.to_string())?;
    let providers = state.db.get_provider_rows(&app_type).map_err(|e| e.to_string())?;
    let provider = providers
        .get(&provider_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("供应商 {provider_id} 不存在"))?;

    let extracted = extract_provider_probe_target(&app_type, provider)?;
    let protocol = ProbeProtocol::parse(Some(&extracted.api_format))?;
    let client_profile = resolve_provider_probe_client_profile(&app_type, provider, protocol);
    let user_agent = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.custom_user_agent_header().ok().flatten());
    let is_full_url = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.is_full_url)
        .unwrap_or(false);
    let api_key_field = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.api_key_field.as_deref());
    let request_headers = merge_provider_probe_headers(&app_type, provider);

    model_probe::probe_models(
        ModelProbeConfig {
            base_url: &extracted.base_url,
            api_key: &extracted.api_key,
            protocol,
            client_profile,
            is_full_url,
            api_key_field,
            custom_user_agent: user_agent,
            request_headers: request_headers.as_ref(),
            concurrency: concurrency.unwrap_or(DEFAULT_PROBE_CONCURRENCY),
            timeout_secs: timeout_secs.unwrap_or(DEFAULT_PROBE_TIMEOUT_SECS),
        },
        &models,
    )
    .await
}

fn resolve_provider_probe_client_profile(
    app_type: &AppType,
    provider: &Provider,
    protocol: ProbeProtocol,
) -> model_probe::ProbeClientProfile {
    let impersonate_claude_code = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.impersonate_claude_code)
        .unwrap_or(false);
    model_probe::resolve_probe_client_profile(Some(app_type), protocol, impersonate_claude_code)
}

fn parse_optional_app_type(raw: Option<&str>) -> Result<Option<AppType>, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    trimmed
        .parse::<AppType>()
        .map(Some)
        .map_err(|e: AppError| e.to_string())
}

fn merge_provider_probe_headers(
    app_type: &AppType,
    provider: &Provider,
) -> Option<BTreeMap<String, String>> {
    let mut merged: BTreeMap<String, String> = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.local_proxy_request_overrides.as_ref())
        .map(|ov| {
            ov.headers
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default();

    if *app_type == AppType::Agy {
        for (name, raw_value) in
            crate::live::project::agy::row_custom_headers(&provider.settings_config)
        {
            merged.retain(|existing, _| !existing.eq_ignore_ascii_case(&name));
            merged.insert(name, raw_value);
        }
    }

    (!merged.is_empty()).then_some(merged)
}

struct ExtractedProbeTarget {
    base_url: String,
    api_key: String,
    api_format: String,
}

fn is_disallowed_for_probe(app_type: &AppType, provider: &Provider) -> bool {
    if provider.has_official_category() || provider.uses_managed_account_auth() {
        return true;
    }
    if provider
        .meta
        .as_ref()
        .and_then(|meta| meta.auth_binding.as_ref())
        .is_some_and(|binding| binding.source == AuthBindingSource::ManagedAccount)
    {
        return true;
    }
    match app_type {
        AppType::Agy => crate::services::provider::agy_direct::is_official(provider),
        AppType::Copilot => crate::services::provider::copilot_direct::is_official(provider),
        _ => false,
    }
}

fn extract_provider_probe_target(
    app_type: &AppType,
    provider: &Provider,
) -> Result<ExtractedProbeTarget, String> {
    if is_disallowed_for_probe(app_type, provider) {
        return Err("Official or managed OAuth providers do not support model connectivity probing".to_string());
    }

    match app_type {
        AppType::Claude | AppType::ClaudeDesktop => {
            let adapter = ClaudeAdapter::new();
            let base_url = adapter
                .extract_base_url(provider)
                .map_err(|e| format!("Failed to extract base_url: {e}"))?;
            let api_key = adapter
                .extract_auth(provider)
                .map(|auth| auth.api_key)
                .unwrap_or_default();
            let api_format = get_claude_api_format(provider).to_string();
            Ok(ExtractedProbeTarget {
                base_url,
                api_key,
                api_format,
            })
        }
        AppType::Codex => {
            let adapter = CodexAdapter::new();
            let base_url = adapter
                .extract_base_url(provider)
                .map_err(|e| format!("Failed to extract base_url: {e}"))?;
            let api_key = adapter
                .extract_auth(provider)
                .map(|auth| auth.api_key)
                .unwrap_or_default();
            let api_format = provider
                .meta
                .as_ref()
                .and_then(|meta| meta.api_format.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if should_convert_codex_responses_to_chat(provider, "/responses") {
                        "openai_chat".to_string()
                    } else if should_convert_codex_responses_to_anthropic(provider, "/responses") {
                        "anthropic".to_string()
                    } else {
                        "openai_responses".to_string()
                    }
                });
            Ok(ExtractedProbeTarget {
                base_url,
                api_key,
                api_format,
            })
        }
        AppType::Agy => {
            let env = provider.settings_config.get("env");
            let wire_protocol = row_wire_protocol(&provider.settings_config);
            let raw_base_url = env
                .and_then(|e| e.get("GOOGLE_GEMINI_BASE_URL"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let base_url = match (wire_protocol, raw_base_url) {
                (_, Some(url)) => url.to_string(),
                (WIRE_OPENAI, None) => {
                    return Err("Base URL is required for OpenAI protocol".to_string())
                }
                (_, None) => DEFAULT_GEMINI_BASE_URL.to_string(),
            };
            let api_key = env
                .and_then(|e| e.get("GEMINI_API_KEY"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or_default()
                .to_string();
            let api_format = if wire_protocol == WIRE_OPENAI {
                if row_upstream_api_format(&provider.settings_config) == UPSTREAM_API_FORMAT_RESPONSES
                {
                    "openai_responses"
                } else {
                    "openai_chat"
                }
            } else {
                "gemini_native"
            }
            .to_string();
            Ok(ExtractedProbeTarget {
                base_url,
                api_key,
                api_format,
            })
        }
        _ => {
            let adapter = get_adapter(app_type)
                .ok_or_else(|| format!("{} does not support model probing", app_type.as_str()))?;
            let base_url = adapter
                .extract_base_url(provider)
                .map_err(|e| format!("Failed to extract base_url: {e}"))?;
            let api_key = adapter
                .extract_auth(provider)
                .map(|auth| auth.api_key)
                .unwrap_or_default();
            let api_format = provider
                .meta
                .as_ref()
                .and_then(|meta| meta.api_format.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("openai_chat")
                .to_string();
            Ok(ExtractedProbeTarget {
                base_url,
                api_key,
                api_format,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{AuthBinding, AuthBindingSource, ProviderMeta};
    use serde_json::json;

    #[test]
    fn rejects_official_and_managed_oauth_providers() {
        let mut official = Provider::with_id("off".into(), "Official".into(), json!({}), None);
        official.category = Some("official".into());
        assert!(extract_provider_probe_target(&AppType::Claude, &official).is_err());

        let mut managed = Provider::with_id("mgr".into(), "Managed".into(), json!({}), None);
        managed.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".into()),
                account_id: Some("acc-1".into()),
            }),
            ..Default::default()
        });
        assert!(extract_provider_probe_target(&AppType::Codex, &managed).is_err());
    }

    #[test]
    fn extracts_agy_probe_target_by_wire_protocol_and_upstream_format() {
        let genai = Provider::with_id(
            "g".into(),
            "GenAI".into(),
            json!({
                "env": { "GEMINI_API_KEY": "k1" },
                "gateway": { "wireProtocol": "genai" }
            }),
            None,
        );
        let genai_target = extract_provider_probe_target(&AppType::Agy, &genai).unwrap();
        assert_eq!(genai_target.api_format, "gemini_native");
        assert_eq!(genai_target.base_url, DEFAULT_GEMINI_BASE_URL);
        assert_eq!(genai_target.api_key, "k1");

        let chat = Provider::with_id(
            "c".into(),
            "Chat".into(),
            json!({
                "env": {
                    "GEMINI_API_KEY": "k2",
                    "GOOGLE_GEMINI_BASE_URL": "https://ag.fbox360.com/v1"
                },
                "gateway": { "wireProtocol": "openai" }
            }),
            None,
        );
        let chat_target = extract_provider_probe_target(&AppType::Agy, &chat).unwrap();
        assert_eq!(chat_target.api_format, "openai_chat");
        assert_eq!(chat_target.base_url, "https://ag.fbox360.com/v1");
        assert_eq!(chat_target.api_key, "k2");

        let responses = Provider::with_id(
            "r".into(),
            "Responses".into(),
            json!({
                "env": {
                    "GEMINI_API_KEY": "k3",
                    "GOOGLE_GEMINI_BASE_URL": "https://ag.fbox360.com/v1/codex"
                },
                "gateway": {
                    "wireProtocol": "openai",
                    "upstreamApiFormat": "openai_responses"
                }
            }),
            None,
        );
        let responses_target = extract_provider_probe_target(&AppType::Agy, &responses).unwrap();
        assert_eq!(responses_target.api_format, "openai_responses");
        assert_eq!(responses_target.base_url, "https://ag.fbox360.com/v1/codex");
        assert_eq!(responses_target.api_key, "k3");
    }

    #[test]
    fn parse_optional_app_type_handles_empty_valid_and_invalid() {
        assert_eq!(parse_optional_app_type(None).unwrap(), None);
        assert_eq!(parse_optional_app_type(Some("")).unwrap(), None);
        assert_eq!(parse_optional_app_type(Some("   ")).unwrap(), None);
        assert_eq!(
            parse_optional_app_type(Some("claude")).unwrap(),
            Some(AppType::Claude)
        );
        assert_eq!(
            parse_optional_app_type(Some("claude-desktop")).unwrap(),
            Some(AppType::ClaudeDesktop)
        );
        assert_eq!(
            parse_optional_app_type(Some("codex")).unwrap(),
            Some(AppType::Codex)
        );
        assert_eq!(
            parse_optional_app_type(Some(" agy ")).unwrap(),
            Some(AppType::Agy)
        );
        assert!(parse_optional_app_type(Some("unknown")).is_err());
    }

    #[test]
    fn merge_provider_probe_headers_prioritizes_agy_custom_headers_case_insensitively() {
        let mut overrides = std::collections::HashMap::new();
        overrides.insert("User-Agent".to_string(), "override-ua/1.0".to_string());
        overrides.insert("X-Override".to_string(), "from-meta".to_string());

        let mut provider = Provider::with_id(
            "agy-p".into(),
            "Agy".into(),
            json!({
                "gateway": {
                    "customHeaders": {
                        "user-agent": "agy-row-ua/2.0",
                        "X-Agy-Token": "agy-secret-token"
                    }
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            local_proxy_request_overrides: Some(crate::provider::LocalProxyRequestOverrides {
                headers: overrides,
                body: None,
            }),
            ..Default::default()
        });

        let agy_merged = merge_provider_probe_headers(&AppType::Agy, &provider).unwrap();
        assert_eq!(agy_merged.len(), 3);
        assert_eq!(agy_merged.get("user-agent").unwrap(), "agy-row-ua/2.0");
        assert!(!agy_merged.contains_key("User-Agent"));
        assert_eq!(agy_merged.get("X-Override").unwrap(), "from-meta");
        assert_eq!(agy_merged.get("X-Agy-Token").unwrap(), "agy-secret-token");

        // 非 Agy 仅保留 local_proxy_request_overrides
        let claude_merged = merge_provider_probe_headers(&AppType::Claude, &provider).unwrap();
        assert_eq!(claude_merged.len(), 2);
        assert_eq!(claude_merged.get("User-Agent").unwrap(), "override-ua/1.0");
        assert!(!claude_merged.contains_key("X-Agy-Token"));

        let empty = Provider::with_id("e".into(), "Empty".into(), json!({}), None);
        assert_eq!(merge_provider_probe_headers(&AppType::Agy, &empty), None);
    }

    #[tokio::test]
    async fn agy_custom_header_secret_is_redacted_in_probe_error_summary() {
        use axum::{http::StatusCode, routing::post, Json, Router};
        use tokio::net::TcpListener;

        let secret = "agy-row-secret-xyz987";
        let secret_for_srv = secret.to_string();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move || {
                let s = secret_for_srv.clone();
                async move {
                    (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({ "error": { "message": format!("bad token {s}") } })),
                    )
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let provider = Provider::with_id(
            "agy-sec".into(),
            "AgySec".into(),
            json!({
                "gateway": {
                    "customHeaders": {
                        "X-Agy-Token": secret
                    }
                }
            }),
            None,
        );
        let headers = merge_provider_probe_headers(&AppType::Agy, &provider);
        let base_url = format!("http://{addr}");
        let identity = model_probe::ResolvedClientIdentity {
            profile: model_probe::ProbeClientProfile::Antigravity,
            version: "1.0.0".to_string(),
            session_id: None,
        };
        let results = model_probe::probe_models_with_identity(
            ModelProbeConfig {
                base_url: &base_url,
                api_key: "",
                protocol: ProbeProtocol::OpenAiChat,
                client_profile: model_probe::ProbeClientProfile::Antigravity,
                is_full_url: false,
                api_key_field: None,
                custom_user_agent: None,
                request_headers: headers.as_ref(),
                concurrency: 1,
                timeout_secs: 5,
            },
            &["gpt-4o".to_string()],
            &identity,
        )
        .await
        .unwrap();

        assert_eq!(results.len(), 1);
        assert!(!results[0].success);
        assert!(results[0].message.contains("[REDACTED]"));
        assert!(!results[0].message.contains(secret));

        server.abort();
    }

    #[test]
    fn resolve_provider_probe_client_profile_reads_impersonate_flag() {
        let mut codex_impersonate =
            Provider::with_id("c-imp".into(), "CodexImp".into(), json!({}), None);
        codex_impersonate.meta = Some(ProviderMeta {
            impersonate_claude_code: Some(true),
            ..Default::default()
        });
        assert_eq!(
            resolve_provider_probe_client_profile(
                &AppType::Codex,
                &codex_impersonate,
                ProbeProtocol::Anthropic
            ),
            model_probe::ProbeClientProfile::ClaudeCode
        );
        assert_eq!(
            resolve_provider_probe_client_profile(
                &AppType::Codex,
                &codex_impersonate,
                ProbeProtocol::OpenAiResponses
            ),
            model_probe::ProbeClientProfile::CodexCli
        );

        let mut codex_explicit_off =
            Provider::with_id("c-off".into(), "CodexOff".into(), json!({}), None);
        codex_explicit_off.meta = Some(ProviderMeta {
            impersonate_claude_code: Some(false),
            ..Default::default()
        });
        assert_eq!(
            resolve_provider_probe_client_profile(
                &AppType::Codex,
                &codex_explicit_off,
                ProbeProtocol::Anthropic
            ),
            model_probe::ProbeClientProfile::CodexCli
        );
        assert_eq!(
            resolve_provider_probe_client_profile(
                &AppType::Codex,
                &codex_explicit_off,
                ProbeProtocol::OpenAiResponses
            ),
            model_probe::ProbeClientProfile::CodexCli
        );

        let codex_default = Provider::with_id("c-def".into(), "CodexDef".into(), json!({}), None);
        assert_eq!(
            resolve_provider_probe_client_profile(
                &AppType::Codex,
                &codex_default,
                ProbeProtocol::Anthropic
            ),
            model_probe::ProbeClientProfile::CodexCli
        );
    }
}
