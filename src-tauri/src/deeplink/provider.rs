//! Provider import from deep link
//!
//! Handles importing provider configurations via ccswitch:// URLs.

use super::codex_link::{self, CodexLinkConfig};
use super::utils::{decode_base64_param, infer_homepage_from_endpoint};
use super::DeepLinkImportRequest;
use crate::claude_desktop_config::{is_claude_safe_model_id, DEFAULT_PROXY_ROUTES};
use crate::error::AppError;
use crate::provider::{
    ClaudeDesktopMode, ClaudeDesktopModelRoute, Provider, ProviderMeta, UsageScript,
};
use crate::services::ProviderService;
use crate::store::AppState;
use crate::AppType;
use serde_json::json;
use std::str::FromStr;

/// Import a provider from a deep link request
///
/// This function:
/// 1. Validates the request
/// 2. Merges config file if provided (v3.8+)
/// 3. Converts it to a Provider structure
/// 4. Delegates to ProviderService for actual import
/// 5. Optionally sets as current provider if enabled=true
pub fn import_provider_from_deeplink(
    state: &AppState,
    request: DeepLinkImportRequest,
) -> Result<String, AppError> {
    // Verify this is a provider request
    if request.resource != "provider" {
        return Err(AppError::InvalidInput(format!(
            "Expected provider resource, got '{}'",
            request.resource
        )));
    }

    // Step 1: Merge config file if provided (v3.8+)
    let mut merged_request = parse_and_merge_config(&request)?;

    // Extract required fields (now as Option)
    let app_str = merged_request
        .app
        .clone()
        .ok_or_else(|| AppError::InvalidInput("Missing 'app' field for provider".to_string()))?;

    // Copilot also accepts a native bearerToken, checked in build_copilot_settings.
    if app_str != "copilot" {
        let api_key = merged_request.api_key.as_ref().ok_or_else(|| {
            AppError::InvalidInput("API key is required (either in URL or config file)".to_string())
        })?;

        if api_key.is_empty() {
            return Err(AppError::InvalidInput(
                "API key cannot be empty".to_string(),
            ));
        }
    }

    // Get endpoint: supports comma-separated multiple URLs (first is primary)
    let endpoint_str = merged_request.endpoint.as_ref().ok_or_else(|| {
        AppError::InvalidInput("Endpoint is required (either in URL or config file)".to_string())
    })?;

    // Parse endpoints: split by comma, first is primary
    let all_endpoints: Vec<String> = endpoint_str
        .split(',')
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty())
        .collect();

    let primary_endpoint = all_endpoints
        .first()
        .ok_or_else(|| AppError::InvalidInput("Endpoint cannot be empty".to_string()))?;

    // Auto-infer homepage from endpoint if not provided
    if merged_request
        .homepage
        .as_ref()
        .is_none_or(|s| s.is_empty())
    {
        merged_request.homepage = infer_homepage_from_endpoint(primary_endpoint);
    }

    let homepage = merged_request.homepage.as_ref().ok_or_else(|| {
        AppError::InvalidInput("Homepage is required (either in URL or config file)".to_string())
    })?;

    if homepage.is_empty() {
        return Err(AppError::InvalidInput(
            "Homepage cannot be empty".to_string(),
        ));
    }

    let name = merged_request
        .name
        .clone()
        .ok_or_else(|| AppError::InvalidInput("Missing 'name' field for provider".to_string()))?;

    // Parse app type
    let app_type = AppType::from_str(&app_str)
        .map_err(|_| AppError::InvalidInput(format!("Invalid app type: {app_str}")))?;

    // Build provider configuration based on app type
    let mut provider = build_provider_from_request(&app_type, &merged_request)?;

    provider.id = if matches!(app_type, AppType::Copilot) {
        copilot_link_provider_id(state, &name)?
    } else {
        let timestamp = chrono::Utc::now().timestamp_millis();
        let sanitized_name = name
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
            .collect::<String>()
            .to_lowercase();
        format!("{sanitized_name}-{timestamp}")
    };

    let provider_id = provider.id.clone();

    // `enabled` 是确认框里「导入后立即切换 / 添加到应用」开关的值（链接里的 `enabled` 只是它的
    // 初始值）。累加式应用（OpenCode、OpenClaw、Hermes、Pi）没有「切换」：开关决定这家要不要
    // 写进应用的配置文件；旧链接没写时照旧写进去。切换式应用开关关闭时只存进列表：`add` 在
    // 还没有当前供应商时会让这家直接生效，所以走不写客户端配置的路径。
    let additive = app_type.spec().additive;
    let activate = if additive {
        merged_request.enabled.unwrap_or(true)
    } else {
        merged_request.enabled.unwrap_or(false)
    };

    if activate || additive {
        ProviderService::add(state, app_type.clone(), provider, activate)?;
    } else {
        ProviderService::add_without_switching(state, app_type.clone(), provider)?;
    }

    // Add extra endpoints as custom endpoints (skip first one as it's the primary)
    for ep in all_endpoints.iter().skip(1) {
        let normalized = ep.trim().trim_end_matches('/').to_string();
        if !normalized.is_empty() {
            if let Err(e) = ProviderService::add_custom_endpoint(
                state,
                app_type.clone(),
                &provider_id,
                normalized.clone(),
            ) {
                log::warn!(
                    "Failed to add custom endpoint '{}': {e}",
                    crate::url_for_log(&normalized)
                );
            }
        }
    }

    // If enabled=true, set as current provider.
    if !additive && activate {
        ProviderService::switch(state, app_type.clone(), &provider_id)?;
        log::info!("Provider '{provider_id}' set as current for {app_type:?}");
    }

    Ok(provider_id)
}

/// Copilot CLI 的卡片 id 就是 `/model` 里 `<id>/<模型>` 的前缀，用户看得见：取名字的
/// ASCII slug（`deepseek`），和库里或 providers.json 里已有的撞了就加 `-2`、`-3`…
fn copilot_link_provider_id(state: &AppState, name: &str) -> Result<String, AppError> {
    let slug = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    let mut slug = if slug.is_empty() {
        "provider".to_string()
    } else {
        slug
    };
    // 给 `-NN` 后缀留位置，整体不超过卡片 id 的 64 字符上限。
    slug.truncate(56);
    let slug = slug.trim_end_matches('-').to_string();
    let taken = |id: &str| -> Result<bool, AppError> {
        Ok(state.db.provider_exists(id, &AppType::Copilot)?
            || crate::copilot_config::provider_key_exists(id)?)
    };
    if !taken(&slug)? {
        return Ok(slug);
    }
    for n in 2..1000 {
        let id = format!("{slug}-{n}");
        if !taken(&id)? {
            return Ok(id);
        }
    }
    Ok(format!("{slug}-{}", uuid::Uuid::new_v4().simple()))
}

/// 链接声明的接口格式（`apiFormat`）。站长只学这一套词，各应用换算成自己的字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApiFormat {
    Anthropic,
    OpenAiChat,
    OpenAiResponses,
    GeminiNative,
}

impl ApiFormat {
    const VALUES: &'static str = "anthropic, openai_chat, openai_responses, gemini_native";

    fn parse(value: &str) -> Result<Self, AppError> {
        match value.trim() {
            "anthropic" => Ok(Self::Anthropic),
            "openai_chat" => Ok(Self::OpenAiChat),
            "openai_responses" => Ok(Self::OpenAiResponses),
            "gemini_native" => Ok(Self::GeminiNative),
            other => Err(AppError::InvalidInput(format!(
                "Unsupported apiFormat '{other}'; use one of: {}",
                Self::VALUES
            ))),
        }
    }

    /// 这个格式在应用里对应的值；应用不支持这种接口时为 `None`。
    fn native_value(self, app_type: &AppType) -> Option<&'static str> {
        use ApiFormat::*;
        match (app_type, self) {
            (AppType::Claude | AppType::ClaudeDesktop, Anthropic) => Some("anthropic"),
            (AppType::Claude | AppType::ClaudeDesktop | AppType::Codex, OpenAiChat) => {
                Some("openai_chat")
            }
            (AppType::Claude | AppType::ClaudeDesktop | AppType::Codex, OpenAiResponses) => {
                Some("openai_responses")
            }
            (AppType::Claude | AppType::ClaudeDesktop | AppType::Codex, GeminiNative) => {
                Some("gemini_native")
            }
            (AppType::Codex, Anthropic) => Some("anthropic"),
            (AppType::Agy, GeminiNative) => Some(crate::live::project::agy::WIRE_GENAI),
            (AppType::Agy, OpenAiChat) => Some(crate::live::project::agy::WIRE_OPENAI),
            (AppType::Copilot, Anthropic) => Some("anthropic"),
            (AppType::Copilot, OpenAiChat) => Some("completions"),
            (AppType::Copilot, OpenAiResponses) => Some("responses"),
            _ => None,
        }
    }

    /// 链接没写 `apiFormat` 时各应用用的格式（保持旧链接的行为）。
    fn default_for(app_type: &AppType) -> Self {
        match app_type {
            AppType::Claude | AppType::ClaudeDesktop => Self::Anthropic,
            AppType::Codex => Self::OpenAiResponses,
            AppType::Agy => Self::GeminiNative,
            AppType::Copilot => Self::OpenAiChat,
        }
    }
}

/// 核对链接的 `apiFormat` 在这个应用上是否可用（解析和导入两处都调）。
pub(super) fn check_api_format(app: &str, value: &str) -> Result<(), AppError> {
    let app_type = AppType::from_str(app)
        .map_err(|_| AppError::InvalidInput(format!("Invalid app type: {app}")))?;
    let format = ApiFormat::parse(value)?;
    if format.native_value(&app_type).is_none() {
        return Err(AppError::InvalidInput(format!(
            "apiFormat '{}' is not supported for app '{app}'",
            value.trim()
        )));
    }
    Ok(())
}

/// 链接声明的格式，已核对过这个应用支持它；没写时为 `None`。
fn link_api_format(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Result<Option<ApiFormat>, AppError> {
    let Some(value) = request.api_format.as_deref() else {
        return Ok(None);
    };
    check_api_format(app_type.as_str(), value)?;
    ApiFormat::parse(value).map(Some)
}

/// 应用配置里选择协议的字段值：链接写了就按链接，没写用应用默认。
fn native_protocol(app_type: &AppType, api_format: Option<ApiFormat>) -> &'static str {
    let format = api_format.unwrap_or_else(|| ApiFormat::default_for(app_type));
    format
        .native_value(app_type)
        .or_else(|| ApiFormat::default_for(app_type).native_value(app_type))
        .unwrap_or_default()
}

/// 累加式应用读配置时会解释的字符串写法，链接带了就拒绝导入。
pub(super) fn check_link_values(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Result<(), AppError> {
    if !app_type.spec().additive {
        return Ok(());
    }
    let fields = [
        ("name", request.name.as_deref()),
        ("endpoint", request.endpoint.as_deref()),
        ("apiKey", request.api_key.as_deref()),
        ("model", request.model.as_deref()),
    ];
    for (field, value) in fields {
        let Some(value) = value else { continue };
        if has_dynamic_reference(value) {
            return Err(AppError::InvalidInput(format!(
                "The link's '{field}' uses syntax that {} would expand into a command, an \
                 environment variable or a local file; it cannot be imported from a link. Add the \
                 provider manually instead.",
                app_type.as_str()
            )));
        }
    }
    Ok(())
}

/// 值里有没有环境变量或文件引用。`${` 与 `{env:` / `{file:` 对累加式应用均拒绝。
fn has_dynamic_reference(value: &str) -> bool {
    value.contains("${") || value.contains("{env:") || value.contains("{file:")
}

/// Build a Provider structure from a deep link request
pub(crate) fn build_provider_from_request(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Result<Provider, AppError> {
    let api_format = link_api_format(app_type, request)?;
    check_link_values(app_type, request)?;
    let settings_config = match app_type {
        AppType::Claude | AppType::ClaudeDesktop => build_claude_settings(request),
        AppType::Codex => build_codex_settings(request)?,
        AppType::Copilot => build_copilot_settings(request, api_format)?,
        AppType::Agy => build_agy_settings(request, api_format)?,
    };

    // Build usage script configuration if provided
    let mut meta = build_provider_meta(app_type, request)?;
    if matches!(app_type, AppType::ClaudeDesktop) {
        fill_claude_desktop_card(
            meta.get_or_insert_with(ProviderMeta::default),
            request,
            api_format,
        )?;
    }
    // Claude Code、Codex 的格式记在 meta 上：非原生格式的卡片会带「需要路由」，
    // 切过去时由本地路由转换。链接没写时不加这个字段，和旧链接导入的行一致。
    if matches!(app_type, AppType::Claude | AppType::Codex) {
        if let Some(value) = api_format.and_then(|format| format.native_value(app_type)) {
            meta.get_or_insert_with(ProviderMeta::default).api_format = Some(value.to_string());
        }
    }

    let provider = Provider {
        id: String::new(), // Will be generated by caller
        name: request.name.clone().unwrap_or_default(),
        settings_config,
        website_url: request.homepage.clone(),
        category: None,
        created_at: None,
        sort_index: None,
        notes: request.notes.clone(),
        meta,
        icon: request.icon.clone(),
        icon_color: None,
        in_failover_queue: false,
    };

    Ok(provider)
}

/// Get primary endpoint from request (first one if comma-separated)
fn get_primary_endpoint(request: &DeepLinkImportRequest) -> String {
    request
        .endpoint
        .as_ref()
        .and_then(|ep| ep.split(',').next())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn normalize_deeplink_api_key(api_key: &str) -> String {
    api_key.trim().to_string()
}

fn normalize_deeplink_base_url(base_url: &str) -> String {
    base_url.trim().trim_end_matches('/').to_string()
}

fn usage_api_key_override(request: &DeepLinkImportRequest) -> Option<String> {
    let usage_api_key = normalize_deeplink_api_key(request.usage_api_key.as_deref()?);
    if usage_api_key.is_empty() {
        return None;
    }

    let provider_api_key = request
        .api_key
        .as_deref()
        .map(normalize_deeplink_api_key)
        .unwrap_or_default();

    if !provider_api_key.is_empty() && usage_api_key == provider_api_key {
        None
    } else {
        Some(usage_api_key)
    }
}

fn usage_base_url_override(request: &DeepLinkImportRequest) -> Option<String> {
    let usage_base_url = normalize_deeplink_base_url(request.usage_base_url.as_deref()?);
    if usage_base_url.is_empty() {
        return None;
    }

    let provider_base_url = normalize_deeplink_base_url(&get_primary_endpoint(request));

    if !provider_base_url.is_empty() && usage_base_url == provider_base_url {
        None
    } else {
        Some(usage_base_url)
    }
}

/// 主地址命中套餐用量路由表时返回套餐 id，规则同前端 `injectCodingPlanUsageScript`：
/// 所有应用一视同仁，只有 ZenMux 限 Claude（它的查询直接 GET base_url，
/// 其他应用的推理地址没验证过能返回额度）。
fn link_coding_plan_provider(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Option<&'static str> {
    let id = crate::services::coding_plan::detect_provider_id(&get_primary_endpoint(request))?;
    (id != "zenmux" || matches!(app_type, AppType::Claude)).then_some(id)
}

/// Build provider meta with usage script configuration
fn build_provider_meta(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Result<Option<ProviderMeta>, AppError> {
    let coding_plan_provider = link_coding_plan_provider(app_type, request);

    // Check if any usage script fields are provided
    if coding_plan_provider.is_none()
        && request.usage_script.is_none()
        && request.usage_enabled.is_none()
        && request.usage_api_key.is_none()
        && request.usage_base_url.is_none()
        && request.usage_access_token.is_none()
        && request.usage_user_id.is_none()
        && request.usage_auto_interval.is_none()
    {
        return Ok(None);
    }

    // Decode usage script code if provided
    let code = if let Some(script_b64) = &request.usage_script {
        let decoded = decode_base64_param("usage_script", script_b64)?;
        String::from_utf8(decoded)
            .map_err(|e| AppError::InvalidInput(format!("Invalid UTF-8 in usage_script: {e}")))?
    } else {
        String::new()
    };

    // 套餐地址且没带脚本：和在应用里新建一样，按套餐额度查询并默认启用
    // （链接写了 `usageEnabled` 仍照办）。额度走后端固定端点，不执行任何脚本。
    // 火山例外：查额度要账号级 AccessKey，链接里没有，默认启用只会显示「额度查询失败」，
    // 所以只预选套餐不启用（前端 `codingPlanEnabledByDefault` 与此一致）。
    if let (Some(provider_id), true) = (coding_plan_provider, code.is_empty()) {
        return Ok(Some(ProviderMeta {
            usage_script: Some(UsageScript {
                enabled: request.usage_enabled.unwrap_or(provider_id != "volcengine"),
                language: "javascript".to_string(),
                code,
                timeout: Some(10),
                api_key: usage_api_key_override(request),
                base_url: usage_base_url_override(request),
                access_token: None,
                user_id: None,
                template_type: Some("token_plan".to_string()),
                auto_query_interval: request.usage_auto_interval.or(Some(5)),
                coding_plan_provider: Some(provider_id.to_string()),
                access_key_id: None,
                secret_access_key: None,
                team_organization_id: None,
                team_project_id: None,
            }),
            ..Default::default()
        }));
    }

    // 启用状态：链接写了 `usageEnabled` 就照办；没写时，带了脚本就启用。
    //
    // 站长放脚本就是为了让用户看到余额，导入后还要再手动打开一次是多余的一步。
    // 默认启用的代价可控：脚本跑在受限的 QuickJS 里，只能发一个请求，且必须是
    // 与 base_url 同源的 HTTPS（`usage_script::validate_request_url`；深链接导入
    // 的脚本没有 template_type，不算自定义模板，这项检查不会被跳过）。
    //
    // 用户的同意仍然体现在确认框：完整的脚本正文和启用徽章都展示过之后才点导入，
    // 所以那两处展示是本设计的承重部分，不可省略。前端徽章的判断必须和这里一致。
    // 链接想导入但不启用，就显式写 `usageEnabled=false`。
    let enabled = request.usage_enabled.unwrap_or(!code.is_empty());

    let usage_script = UsageScript {
        enabled,
        language: "javascript".to_string(),
        code,
        timeout: Some(10),
        api_key: usage_api_key_override(request),
        base_url: usage_base_url_override(request),
        access_token: request.usage_access_token.clone(),
        user_id: request.usage_user_id.clone(),
        template_type: None, // Deeplink providers don't specify template type (will use backward compatibility logic)
        auto_query_interval: request.usage_auto_interval,
        coding_plan_provider: None,
        access_key_id: None,
        secret_access_key: None,
        team_organization_id: None,
        team_project_id: None,
    };

    Ok(Some(ProviderMeta {
        usage_script: Some(usage_script),
        ..Default::default()
    }))
}

/// Build Claude settings configuration
///
/// Merges env from the inline config (if any) with the standard fields from URL params.
/// URL params take priority — they overwrite same-named fields from the config.
/// Non-standard env fields (e.g. `ANTHROPIC_CUSTOM_HEADERS`, `API_TIMEOUT_MS`,
/// `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS`, ...) are preserved as-is so that
/// providers requiring extra environment variables work after deeplink import.
fn build_claude_settings(request: &DeepLinkImportRequest) -> serde_json::Value {
    // Start from the full env block in the inline config (if present), so any
    // custom env vars the user passed via `config=<base64-json>` survive the
    // import. Falling back to an empty map keeps the previous behavior for
    // deeplinks that don't carry a config field.
    let mut env = extract_claude_config_env(request).unwrap_or_default();

    // Now overwrite / fill in the standard fields from URL params. URL params
    // are authoritative because they're what the deeplink builder put on the
    // wire — for Claude these are: ANTHROPIC_AUTH_TOKEN, ANTHROPIC_BASE_URL,
    // ANTHROPIC_MODEL, and the haiku/sonnet/opus/fable model aliases.
    env.insert(
        "ANTHROPIC_AUTH_TOKEN".to_string(),
        json!(request.api_key.clone().unwrap_or_default()),
    );
    env.insert(
        "ANTHROPIC_BASE_URL".to_string(),
        json!(get_primary_endpoint(request)),
    );

    // Add default model if provided
    if let Some(model) = &request.model {
        env.insert("ANTHROPIC_MODEL".to_string(), json!(model));
    }

    // Add Claude-specific model fields (v3.7.1+)
    if let Some(haiku_model) = &request.haiku_model {
        env.insert(
            "ANTHROPIC_DEFAULT_HAIKU_MODEL".to_string(),
            json!(haiku_model),
        );
    }
    if let Some(sonnet_model) = &request.sonnet_model {
        env.insert(
            "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
            json!(sonnet_model),
        );
    }
    if let Some(opus_model) = &request.opus_model {
        env.insert(
            "ANTHROPIC_DEFAULT_OPUS_MODEL".to_string(),
            json!(opus_model),
        );
    }
    if let Some(fable_model) = &request.fable_model {
        env.insert(
            "ANTHROPIC_DEFAULT_FABLE_MODEL".to_string(),
            json!(fable_model),
        );
    }

    json!({ "env": env })
}

/// Claude Desktop 只认 `claude-*` 模型名，按链接里的模型名分成两种卡：Anthropic 格式、模型全是
/// Claude 名字（或没写模型）的导成直连卡；有别的名字或别的格式的导成模型映射卡，经本地路由转发，
/// 和在 Desktop 页面手动新建的映射卡一样占满四档，没单独写模型的档用链接的主模型。
fn fill_claude_desktop_card(
    meta: &mut ProviderMeta,
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<(), AppError> {
    let trimmed = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let format = api_format.unwrap_or(ApiFormat::Anthropic);
    let models: Vec<String> = [
        &request.model,
        &request.sonnet_model,
        &request.opus_model,
        &request.haiku_model,
        &request.fable_model,
    ]
    .into_iter()
    .filter_map(trimmed)
    .collect();

    if format == ApiFormat::Anthropic && models.iter().all(|model| is_claude_safe_model_id(model)) {
        meta.claude_desktop_mode = Some(ClaudeDesktopMode::Direct);
        meta.api_format = Some("anthropic".to_string());
        meta.claude_desktop_model_routes = models
            .into_iter()
            .map(|model| {
                let route = ClaudeDesktopModelRoute {
                    model: model.clone(),
                    label_override: None,
                    supports_1m: None,
                };
                (model, route)
            })
            .collect();
        return Ok(());
    }

    let primary = models.first().cloned().ok_or_else(|| {
        AppError::InvalidInput(
            "Claude Desktop links that use a non-Anthropic apiFormat need a model; add 'model' \
             to the link"
                .to_string(),
        )
    })?;
    meta.claude_desktop_mode = Some(ClaudeDesktopMode::Proxy);
    meta.api_format = format
        .native_value(&AppType::ClaudeDesktop)
        .map(str::to_string);
    meta.claude_desktop_model_routes = DEFAULT_PROXY_ROUTES
        .iter()
        .map(|route| {
            let tier = match route.env_key {
                "ANTHROPIC_DEFAULT_SONNET_MODEL" => trimmed(&request.sonnet_model),
                "ANTHROPIC_DEFAULT_OPUS_MODEL" => trimmed(&request.opus_model),
                "ANTHROPIC_DEFAULT_HAIKU_MODEL" => trimmed(&request.haiku_model),
                "ANTHROPIC_DEFAULT_FABLE_MODEL" => trimmed(&request.fable_model),
                _ => None,
            };
            let upstream = tier.unwrap_or_else(|| primary.clone());
            let mapped = ClaudeDesktopModelRoute {
                model: upstream.clone(),
                label_override: Some(upstream),
                supports_1m: None,
            };
            (route.route_id.to_string(), mapped)
        })
        .collect();
    Ok(())
}

/// Decode and extract the `env` object from the deeplink's inline config payload.
///
/// Returns `None` when no config is attached, when the payload can't be
/// decoded/parsed, or when it doesn't contain a Claude-style `env` object.
/// This is a best-effort accessor — we deliberately don't surface parse
/// errors here because `parse_and_merge_config` will have already validated
/// the payload during the merge phase; any failure at this point just means
/// "fall back to URL-param-only behavior".
fn extract_claude_config_env(
    request: &DeepLinkImportRequest,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    // Only the inline base64 config carries an env block. Remote config_url
    // is not implemented yet (see parse_and_merge_config), so nothing else to
    // try here.
    let config_b64 = request.config.as_ref()?;

    // Honor the declared format; default to JSON like parse_and_merge_config does.
    let format = request.config_format.as_deref().unwrap_or("json");
    if format != "json" {
        // Claude config is always JSON in practice. TOML/other formats aren't
        // expected on this app path, so don't try to handle them — safer to
        // fall back than to risk silently producing the wrong shape.
        return None;
    }

    // Decode the base64 payload. We re-decode here rather than threading the
    // already-decoded value through every build_* function, because the call
    // graph (parse_and_merge_config is pub and called separately for preview)
    // makes signature changes invasive. Decode cost is negligible on this
    // one-shot import path.
    let decoded = decode_base64_param("config", config_b64).ok()?;
    let json_str = std::str::from_utf8(&decoded).ok()?;
    let value: serde_json::Value = serde_json::from_str(json_str).ok()?;

    // Pull out the env object — same shape as Claude's own settings.json.
    value.get("env").and_then(|v| v.as_object()).cloned()
}

/// Build Codex settings configuration
///
/// 链接附带了 `config.toml` 时，按白名单收下其中属于这个供应商的部分（[`codex_link`]）；
/// 没带时用固定模板。模板的字节由 golden 测试锁住：降级后旧版会把行里的 config 整份写进
/// live，已发布的行形状不能变。
fn build_codex_settings(request: &DeepLinkImportRequest) -> Result<serde_json::Value, AppError> {
    let provider_display_name = request
        .name
        .as_deref()
        .unwrap_or("custom")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    let provider_display_name = if provider_display_name.is_empty() {
        "custom".to_string()
    } else {
        provider_display_name
    };

    // Model name: use deeplink model or default
    let model_name = request
        .model
        .as_deref()
        .unwrap_or("gpt-5-codex")
        .to_string();

    // Endpoint: normalize trailing slashes (use primary endpoint only)
    let endpoint = get_primary_endpoint(request)
        .trim()
        .trim_end_matches('/')
        .to_string();

    let link_config = match decode_link_config(request)? {
        Some(config) => codex_link::config_text(&config)?,
        None => None,
    };
    if let Some(text) = link_config {
        let config = CodexLinkConfig::parse(&text)?.render(
            &provider_display_name,
            &endpoint,
            &model_name,
            request.api_key.as_deref().unwrap_or_default(),
        )?;
        return Ok(json!({
            "auth": {
                "OPENAI_API_KEY": request.api_key,
            },
            "config": config
        }));
    }

    let provider_display_name = toml_edit::Value::from(provider_display_name.as_str()).to_string();
    let model_name = toml_edit::Value::from(model_name.as_str()).to_string();
    let endpoint = toml_edit::Value::from(endpoint.as_str()).to_string();

    // Build config.toml content
    let config_toml = format!(
        r#"model_provider = "custom"
model = {model_name}
model_reasoning_effort = "high"

[model_providers.custom]
name = {provider_display_name}
base_url = {endpoint}
wire_api = "responses"
requires_openai_auth = true
"#
    );

    Ok(json!({
        "auth": {
            "OPENAI_API_KEY": request.api_key,
        },
        "config": config_toml
    }))
}

/// Copilot CLI 自带模型卡：链接指定首选模型，保留内嵌配置中的其他模型。
/// Copilot 不调上游 `/models`，链接必须带模型。
fn build_copilot_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<serde_json::Value, AppError> {
    let model = required_link_model(&AppType::Copilot, request)?;
    let mut provider = serde_json::Map::new();
    match native_protocol(&AppType::Copilot, api_format) {
        "anthropic" => {
            provider.insert("type".into(), json!("anthropic"));
        }
        wire => {
            provider.insert("type".into(), json!("openai"));
            provider.insert("wireApi".into(), json!(wire));
        }
    }
    provider.insert("baseUrl".into(), json!(get_primary_endpoint(request)));
    let config = decode_link_config(request)?;
    let inline = config
        .as_ref()
        .map(CopilotLinkConfig::parse)
        .transpose()?
        .unwrap_or_default();
    let (key, value) = if let Some(key) = request.api_key.as_deref() {
        ("apiKey", key.trim())
    } else if let Some(token) = inline.bearer_token {
        ("bearerToken", token)
    } else {
        return Err(AppError::InvalidInput(
            "Copilot CLI needs an API key or bearer token".into(),
        ));
    };
    if value.is_empty() || has_dynamic_reference(value) {
        return Err(AppError::InvalidInput(
            "Invalid Copilot CLI credential in link".into(),
        ));
    }
    provider.insert(key.into(), json!(value));

    let mut models = vec![json!({"id": model})];
    if config
        .as_ref()
        .and_then(|value| value.get("provider"))
        .is_some()
    {
        models.extend(
            inline
                .models
                .into_iter()
                .filter(|id| *id != model)
                .map(|id| json!({"id": id})),
        );
    }
    Ok(json!({ "provider": provider, "models": models }))
}

fn build_gemini_settings(request: &DeepLinkImportRequest) -> serde_json::Value {
    let mut env = serde_json::Map::new();
    env.insert("GEMINI_API_KEY".to_string(), json!(request.api_key));
    env.insert(
        "GOOGLE_GEMINI_BASE_URL".to_string(),
        json!(get_primary_endpoint(request)),
    );

    // Add model if provided
    if let Some(model) = &request.model {
        env.insert("GEMINI_MODEL".to_string(), json!(model));
    }

    json!({ "env": env })
}

/// 链接的主模型。没有模型就选不到任何模型，解析时已要求链接带上；
/// 从 `config` 合并来的请求再查一次。
fn required_link_model<'a>(
    app_type: &AppType,
    request: &'a DeepLinkImportRequest,
) -> Result<&'a str, AppError> {
    request
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .ok_or_else(|| {
            AppError::InvalidInput(format!(
                "{} providers need a model; add 'model' to the link",
                app_type.as_str()
            ))
        })
}

// =============================================================================
// Config Merge Logic
// =============================================================================

/// 解码链接的 `config` 参数（Base64），按 `configFormat` 解析成 JSON 值。没带时返回 `None`。
fn decode_link_config(
    request: &DeepLinkImportRequest,
) -> Result<Option<serde_json::Value>, AppError> {
    let config_content = if let Some(config_b64) = &request.config {
        let decoded = decode_base64_param("config", config_b64)?;
        String::from_utf8(decoded)
            .map_err(|e| AppError::InvalidInput(format!("Invalid UTF-8 in config: {e}")))?
    } else if request.config_url.is_some() {
        return Err(AppError::InvalidInput(
            "Remote config URL is not yet supported. Use inline config instead.".to_string(),
        ));
    } else {
        return Ok(None);
    };

    let format = request.config_format.as_deref().unwrap_or("json");
    let config_value = match format {
        "json" => serde_json::from_str(&config_content)
            .map_err(|e| AppError::InvalidInput(format!("Invalid JSON config: {e}")))?,
        "toml" => {
            let toml_value: toml::Value = toml::from_str(&config_content)
                .map_err(|e| AppError::InvalidInput(format!("Invalid TOML config: {e}")))?;
            serde_json::to_value(toml_value)
                .map_err(|e| AppError::Message(format!("Failed to convert TOML to JSON: {e}")))?
        }
        _ => {
            return Err(AppError::InvalidInput(format!(
                "Unsupported config format: {format}"
            )))
        }
    };
    Ok(Some(config_value))
}

/// Parse and merge configuration from Base64 encoded config or remote URL
///
/// Priority: URL params > inline config > remote config
pub fn parse_and_merge_config(
    request: &DeepLinkImportRequest,
) -> Result<DeepLinkImportRequest, AppError> {
    let Some(config_value) = decode_link_config(request)? else {
        return Ok(request.clone());
    };

    // Extract values from config based on app type and merge with URL params
    let mut merged = request.clone();

    // MCP, Skill and other resource types don't need config merging
    if request.resource != "provider" {
        return Ok(merged);
    }

    match request.app.as_deref().unwrap_or("") {
        "claude" | "claude-desktop" => merge_claude_config(&mut merged, &config_value)?,
        "codex" => merge_codex_config(&mut merged, &config_value)?,
        "agy" => merge_agy_config(&mut merged, &config_value)?,
        "copilot" => merge_copilot_config(&mut merged, &config_value)?,
        "" => {
            // No app specified, skip merging
            return Ok(merged);
        }
        _ => {
            return Err(AppError::InvalidInput(format!(
                "Invalid app type: {:?}",
                request.app
            )))
        }
    }

    Ok(merged)
}

/// Merge Claude configuration from config file
fn merge_claude_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    let env = config
        .get("env")
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            AppError::InvalidInput("Claude config must have 'env' object".to_string())
        })?;

    // Auto-fill API key if not provided in URL
    if request.api_key.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(token) = env.get("ANTHROPIC_AUTH_TOKEN").and_then(|v| v.as_str()) {
            request.api_key = Some(token.to_string());
        }
    }

    // Auto-fill endpoint if not provided in URL
    if request.endpoint.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(base_url) = env.get("ANTHROPIC_BASE_URL").and_then(|v| v.as_str()) {
            request.endpoint = Some(base_url.to_string());
        }
    }

    // Auto-fill homepage from endpoint if not provided
    if request.homepage.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(endpoint) = request.endpoint.as_ref().filter(|s| !s.is_empty()) {
            request.homepage = infer_homepage_from_endpoint(endpoint);
            if request.homepage.is_none() {
                request.homepage = Some("https://anthropic.com".to_string());
            }
        }
    }

    // Auto-fill model fields (URL params take priority)
    if request.model.is_none() {
        request.model = env
            .get("ANTHROPIC_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if request.haiku_model.is_none() {
        request.haiku_model = env
            .get("ANTHROPIC_DEFAULT_HAIKU_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if request.sonnet_model.is_none() {
        request.sonnet_model = env
            .get("ANTHROPIC_DEFAULT_SONNET_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if request.opus_model.is_none() {
        request.opus_model = env
            .get("ANTHROPIC_DEFAULT_OPUS_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if request.fable_model.is_none() {
        request.fable_model = env
            .get("ANTHROPIC_DEFAULT_FABLE_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }

    Ok(())
}

/// Merge Codex configuration from config file
fn merge_codex_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    let config_text = codex_link::config_text(config)?;
    // 先过白名单：拒绝的键在确认框打开时就报出来，而不是点了导入才失败
    let link = config_text
        .as_deref()
        .map(CodexLinkConfig::parse)
        .transpose()?;

    // Auto-fill API key from auth.OPENAI_API_KEY or Codex mobile-compatible bearer token.
    if request.api_key.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(api_key) =
            crate::codex_config::extract_codex_api_key(config.get("auth"), config_text.as_deref())
        {
            request.api_key = Some(api_key.to_string());
        }
    }
    // 只给了 env_key：Key 在本机环境变量里，不能从不可信的链接导入（同 Grok Build）
    if request.api_key.as_ref().is_none_or(|s| s.is_empty())
        && link.as_ref().is_some_and(|link| link.declares_env_key)
    {
        return Err(AppError::InvalidInput(
            "This link supplies its API key indirectly through `env_key`, which cannot be \
             imported from an untrusted link. Add the provider manually and enter the key \
             yourself."
                .to_string(),
        ));
    }

    // Auto-fill endpoint and model from the selected provider table
    if request.endpoint.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(base_url) = link
            .as_ref()
            .and_then(CodexLinkConfig::base_url)
            .or_else(|| {
                config_text
                    .as_deref()
                    .and_then(crate::codex_config::extract_codex_base_url)
            })
        {
            request.endpoint = Some(base_url);
        }
    }
    if request.model.is_none() {
        request.model = link.as_ref().and_then(CodexLinkConfig::model);
    }

    // Auto-fill homepage from endpoint
    if request.homepage.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(endpoint) = request.endpoint.as_ref().filter(|s| !s.is_empty()) {
            request.homepage = infer_homepage_from_endpoint(endpoint);
            if request.homepage.is_none() {
                request.homepage = Some("https://openai.com".to_string());
            }
        }
    }

    Ok(())
}

/// Import only credentials, endpoint and the model table (see [`agy_model_table`]); arbitrary
/// native settings are not applied.
fn merge_agy_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    let env = config.get("env").unwrap_or(config);
    if !env.is_object() {
        return Err(AppError::InvalidInput(
            "Antigravity config/env must be an object".into(),
        ));
    }
    // URL model > gateway.defaultModel / first listed model > config.model.name > GEMINI_MODEL.
    let table = agy_model_table(config.get("gateway"), request.model.as_deref())?;
    if request.model.is_none() {
        request.model = table
            .get("defaultModel")
            .and_then(|value| value.as_str())
            .map(str::to_string);
    }
    if request.model.is_none() {
        request.model = config
            .pointer("/config/model/name")
            .and_then(|value| value.as_str())
            .map(str::to_string);
    }
    merge_gemini_config(request, env)
}

/// Only import literal credentials, the endpoint, and model IDs from inline configuration.
#[derive(Default)]
struct CopilotLinkConfig<'a> {
    endpoint: Option<&'a str>,
    api_key: Option<&'a str>,
    bearer_token: Option<&'a str>,
    models: Vec<&'a str>,
}

impl<'a> CopilotLinkConfig<'a> {
    fn parse(config: &'a serde_json::Value) -> Result<Self, AppError> {
        let native = config.get("provider");
        let node = native
            .or_else(|| config.get("env"))
            .unwrap_or(config)
            .as_object()
            .ok_or_else(|| {
                AppError::InvalidInput("Copilot CLI provider config must be an object".into())
            })?;
        let get = |field, legacy| {
            node.get(if native.is_some() { field } else { legacy })
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let mut models = Vec::new();
        if native.is_some() {
            if let Some(entries) = config.get("models") {
                let entries = entries.as_array().ok_or_else(|| {
                    AppError::InvalidInput("Copilot CLI models must be an array".into())
                })?;
                for entry in entries {
                    let id = entry
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|id| !id.is_empty() && !has_dynamic_reference(id))
                        .ok_or_else(|| {
                            AppError::InvalidInput(
                                "Each Copilot CLI model needs a literal model ID".into(),
                            )
                        })?;
                    if !models.contains(&id) {
                        models.push(id);
                    }
                }
            }
        } else if let Some(id) = get("id", "COPILOT_MODEL") {
            models.push(id);
        }
        Ok(Self {
            endpoint: get("baseUrl", "COPILOT_PROVIDER_BASE_URL"),
            api_key: get("apiKey", "COPILOT_PROVIDER_API_KEY"),
            bearer_token: get("bearerToken", "COPILOT_PROVIDER_BEARER_TOKEN"),
            models,
        })
    }
}

fn merge_copilot_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    let inline = CopilotLinkConfig::parse(config)?;
    // A URL apiKey overrides either inline credential. Otherwise Copilot prefers
    // bearerToken. Keep it in the inline config so a second merge retains its type.
    if request.api_key.is_none() && inline.bearer_token.is_none() {
        request.api_key = inline.api_key.map(str::to_owned);
    }
    if request.endpoint.is_none() {
        request.endpoint = inline.endpoint.map(str::to_owned);
    }
    if request.model.is_none() {
        request.model = inline.models.first().map(|id| (*id).to_owned());
    }
    Ok(())
}

/// Merge Gemini configuration from config file
fn merge_gemini_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    // Gemini uses flat env structure
    if request.api_key.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(api_key) = config.get("GEMINI_API_KEY").and_then(|v| v.as_str()) {
            request.api_key = Some(api_key.to_string());
        }
    }

    if request.endpoint.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(base_url) = config
            .get("GOOGLE_GEMINI_BASE_URL")
            .or_else(|| config.get("GEMINI_BASE_URL"))
            .and_then(|v| v.as_str())
        {
            request.endpoint = Some(base_url.to_string());
        }
    }

    if request.model.is_none() {
        request.model = config
            .get("GEMINI_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }

    // Auto-fill homepage from endpoint
    if request.homepage.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(endpoint) = request.endpoint.as_ref().filter(|s| !s.is_empty()) {
            request.homepage = infer_homepage_from_endpoint(endpoint);
            if request.homepage.is_none() {
                request.homepage = Some("https://ai.google.dev".to_string());
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_codex_settings_uses_custom_key_and_preserves_display_name() {
        let request = DeepLinkImportRequest {
            resource: "provider".to_string(),
            app: Some("codex".to_string()),
            name: Some("My \"Relay\"".to_string()),
            endpoint: Some("https://api.example.com/v1/".to_string()),
            api_key: Some("sk-test".to_string()),
            model: Some("gpt-5-codex".to_string()),
            ..Default::default()
        };

        let settings = build_codex_settings(&request).unwrap();
        let config_text = settings
            .get("config")
            .and_then(|value| value.as_str())
            .expect("config text");
        let parsed: toml::Value = toml::from_str(config_text).expect("valid Codex config");

        assert_eq!(
            parsed
                .get("model_provider")
                .and_then(|value| value.as_str()),
            Some("custom")
        );
        let custom_provider = parsed
            .get("model_providers")
            .and_then(|value| value.get("custom"))
            .expect("custom model provider");
        assert_eq!(
            custom_provider.get("name").and_then(|value| value.as_str()),
            Some("My \"Relay\"")
        );
        assert_eq!(
            custom_provider
                .get("base_url")
                .and_then(|value| value.as_str()),
            Some("https://api.example.com/v1")
        );
    }
}

/// 链接可以带进来的模型选项（`gateway.modelOptions.<模型>` 的键）。
const AGY_MODEL_OPTION_KEYS: &[&str] = &[
    "displayName",
    "maxTokens",
    "maxOutputTokens",
    "effortVariants",
    "defaultEffort",
    "supportsImages",
];

/// Antigravity 卡的模型表（行 `gateway` 里的 `models`、`defaultModel`、`modelOptions`），一个模型
/// 都没有时为空。
///
/// `link` 是链接 config 里的 `gateway`，只收模型表，协议看 `apiFormat`，请求头、CA 证书等忽略。
/// 默认模型依次取 `default`（URL 的 `model`）、`gateway.defaultModel`、第一个模型，排到最前
/// （表单里第一行就是默认）。Gemini 4 没写的上下文、思考等级等自动补上，和选预设一样，导入后
/// 就能切强度。
fn agy_model_table(
    link: Option<&serde_json::Value>,
    default: Option<&str>,
) -> Result<serde_json::Map<String, serde_json::Value>, AppError> {
    let mut table = serde_json::Map::new();
    let link = link.filter(|value| !value.is_null());
    if link.is_some_and(|link| !link.is_object()) {
        return Err(AppError::InvalidInput(
            "Antigravity config/gateway must be an object".into(),
        ));
    }
    // 形状不对（模型不是字符串、档位不认识、输出上限太大……）在这里报错，确认框打开时就能看到
    crate::services::provider::agy_direct::validate_gateway_options(
        link.map(|link| {
            json!({
                "models": link.get("models"),
                "defaultModel": link.get("defaultModel"),
                "modelOptions": link.get("modelOptions"),
            })
        })
        .as_ref(),
        true,
    )?;
    let text = |value: &serde_json::Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let field = |key: &str| link.and_then(|link| link.get(key));
    let mut models: Vec<String> = Vec::new();
    let listed = field("models").and_then(serde_json::Value::as_array);
    for id in default
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .or_else(|| field("defaultModel").and_then(text))
        .into_iter()
        .chain(listed.into_iter().flatten().filter_map(text))
    {
        if !models.contains(&id) {
            models.push(id);
        }
    }
    let Some(first) = models.first().cloned() else {
        return Ok(table);
    };

    let mut options = serde_json::Map::new();
    for id in &models {
        let given = field("modelOptions").and_then(|all| all.get(id));
        let mut own: serde_json::Map<String, serde_json::Value> = AGY_MODEL_OPTION_KEYS
            .iter()
            .filter_map(|key| Some((key.to_string(), given?.get(key)?.clone())))
            .filter(|(_, value)| !value.is_null())
            .collect();
        if let Some(serde_json::Value::Object(known)) =
            crate::live::project::agy::gemini_4_model_options(id)
        {
            // 上下文和输出上限互相有约束，链接写了任何一个就都按链接的
            let has_limits = own.contains_key("maxTokens") || own.contains_key("maxOutputTokens");
            for (key, value) in known {
                let limit = matches!(key.as_str(), "maxTokens" | "maxOutputTokens");
                if !(own.contains_key(&key) || limit && has_limits) {
                    own.insert(key, value);
                }
            }
        }
        if !own.is_empty() {
            options.insert(id.clone(), serde_json::Value::Object(own));
        }
    }
    table.insert("models".into(), json!(models));
    table.insert("defaultModel".into(), json!(first));
    if !options.is_empty() {
        table.insert("modelOptions".into(), serde_json::Value::Object(options));
    }
    Ok(table)
}

/// Antigravity 第三方卡：地址和 Key 沿用 Gemini 的 env 形状，协议和模型写进行的 `gateway`
/// 选项，和表单保存的形状一样（`live/project/agy.rs`）。模型不写 `config.model.name`：
/// 那是官方登录卡的显示名，网关不投影它。
fn build_agy_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<serde_json::Value, AppError> {
    use crate::live::project::agy::WIRE_OPENAI;

    let mut settings = build_gemini_settings(request);
    if let Some(env) = settings["env"].as_object_mut() {
        env.remove("GEMINI_MODEL");
    }
    let mut gateway = serde_json::Map::new();
    if api_format.and_then(|format| format.native_value(&AppType::Agy)) == Some(WIRE_OPENAI) {
        // Google 的默认地址不是 Chat Completions，OpenAI 协议必须有地址
        if get_primary_endpoint(request).is_empty() {
            return Err(AppError::InvalidInput(
                "Antigravity OpenAI-compatible gateways need an 'endpoint'".into(),
            ));
        }
        gateway.insert("wireProtocol".into(), json!(WIRE_OPENAI));
    }
    let config = decode_link_config(request)?;
    gateway.extend(agy_model_table(
        config.as_ref().and_then(|config| config.get("gateway")),
        request.model.as_deref(),
    )?);
    if !gateway.is_empty() {
        settings["gateway"] = serde_json::Value::Object(gateway);
    }
    Ok(settings)
}
