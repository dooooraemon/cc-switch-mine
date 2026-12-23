//! Import GitHub Copilot CLI request usage from `session.usage_record` events.
//!
//! Each record is one model call with exact counters. `inputTokens` includes cache reads, so
//! the fresh input comes from `copilotUsage.tokenDetails` (`input`) when present, otherwise
//! from `inputTokens - cacheReadTokens - cacheWriteTokens`. Older CLI versions do not write
//! these events; their sessions are not imported rather than estimated from totals.
//!
//! 供应商归属优先从 `usage.model` 解析 `<供应商>/<模型>` 或 `customendpoint/<供应商>/<模型>`
//! （并剥离前缀作为规范模型名用于展示与定价，`request_model` 保留原始值）；若 `usage.model`
//! 无前缀，再回退到会话当时选的模型（`session.start`/`session.resume` 的 `selectedModel` 或
//! `session.model_change` 的 `newModel`）。BYOK 候选依次按卡片 ID、唯一卡片名称、直存供应商名
//! （显式前缀 / `isByok=true` / 命中实时 `providers.json` 键名）解析；非 BYOK 且携带官方
//! Copilot 元数据时，库中存在唯一官方卡则归入该卡，否则记官方标签（默认 `GitHub Copilot`）；
//! 仍无法确定归属时回退 `_copilot_session`。
use crate::app_config::AppType;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::proxy::usage::parser::TokenUsage;
use crate::services::{
    session_usage::{
        cost_columns, metadata_modified_nanos, update_sync_state_on_conn, SessionSyncResult,
    },
    sql_helpers::INPUT_TOKEN_SEMANTICS_FRESH,
    usage_stats::find_model_pricing,
};
use rust_decimal::Decimal;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{BufRead, BufReader},
    path::Path,
};

pub(crate) fn sync_copilot_usage(
    db: &Database,
    cursors: &crate::services::session_usage::SyncCursors,
) -> Result<SessionSyncResult, AppError> {
    sync_sessions_with_cursors(db, &crate::copilot_config::session_state_dir(), cursors)
}

#[cfg(test)]
fn sync_sessions(db: &Database, root: &Path) -> Result<SessionSyncResult, AppError> {
    let resolver = CopilotProviderResolver::load_db_only(db)?;
    sync_sessions_with_cursors_and_resolver(
        db,
        root,
        &crate::services::session_usage::load_sync_cursors(db)?,
        &resolver,
    )
}

fn sync_sessions_with_cursors(
    db: &Database,
    root: &Path,
    cursors: &crate::services::session_usage::SyncCursors,
) -> Result<SessionSyncResult, AppError> {
    let resolver = CopilotProviderResolver::load(db)?;
    sync_sessions_with_cursors_and_resolver(db, root, cursors, &resolver)
}

fn sync_sessions_with_cursors_and_resolver(
    db: &Database,
    root: &Path,
    cursors: &crate::services::session_usage::SyncCursors,
    resolver: &CopilotProviderResolver,
) -> Result<SessionSyncResult, AppError> {
    let mut result = SessionSyncResult::default();
    let Ok(sessions) = fs::read_dir(root) else {
        return Ok(result);
    };
    for session in sessions.flatten() {
        let path = session.path().join("events.jsonl");
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = metadata_modified_nanos(&meta);
        let key = format!("copilot:v1:{}", path.to_string_lossy());
        if cursors.get(&key).is_some_and(|cursor| {
            cursor.last_modified == modified && cursor.last_line_offset == meta.len() as i64
        }) {
            continue;
        }
        match sync_file(
            db,
            &path,
            &session.file_name().to_string_lossy(),
            &key,
            modified,
            resolver,
        ) {
            Ok(part) => result.merge(part),
            Err(error) => result.errors.push(format!(
                "GitHub Copilot CLI session {}: {error}",
                path.display()
            )),
        }
    }
    Ok(result)
}

/// 无法确定供应商归属时的占位供应商 ID。
const SESSION_PROVIDER_ID: &str = "_copilot_session";

/// 会话专用模型供应商解析：
/// - `customendpoint/<prov>/<model>` -> `Some((prov, model, true))`
/// - `<prov>/<model>` -> `Some((prov, model, false))`
pub(crate) fn parse_session_model_provider(raw: &str) -> Option<(&str, &str, bool)> {
    let trimmed = raw.trim();
    let custom_rest = trimmed
        .get(..15)
        .filter(|prefix| prefix.eq_ignore_ascii_case("customendpoint/"))
        .map(|_| &trimmed[15..]);
    if let Some(rest) = custom_rest {
        let (prov, model) = rest.split_once('/')?;
        let prov = prov.trim();
        let model = model.trim();
        return (!prov.is_empty() && !model.is_empty()).then_some((prov, model, true));
    }
    let (prov, model) = trimmed.split_once('/')?;
    let prov = prov.trim();
    let model = model.trim();
    (!prov.is_empty() && !model.is_empty()).then_some((prov, model, false))
}

/// 在持有 `db.conn` 锁前构建的 Copilot 供应商归属解析器。
pub(crate) struct CopilotProviderResolver {
    cards_by_id: HashSet<String>,
    unique_card_id_by_name: HashMap<String, String>,
    unique_official_card_id: Option<String>,
    live_byok_names: HashSet<String>,
}

impl CopilotProviderResolver {
    pub(crate) fn load(db: &Database) -> Result<Self, AppError> {
        let live_byok_names = crate::copilot_config::get_providers()
            .ok()
            .map(|map| map.into_keys().collect())
            .unwrap_or_default();
        Self::load_with_live_byok_names(db, live_byok_names)
    }

    #[cfg(test)]
    fn load_db_only(db: &Database) -> Result<Self, AppError> {
        Self::load_with_live_byok_names(db, HashSet::new())
    }

    fn load_with_live_byok_names(
        db: &Database,
        live_byok_names: HashSet<String>,
    ) -> Result<Self, AppError> {
        let mut cards_by_id = db.get_provider_ids(&AppType::Copilot)?;
        let rows = db.get_provider_rows(&AppType::Copilot)?;
        let mut name_counts: HashMap<String, usize> = HashMap::new();
        let mut name_to_id: HashMap<String, String> = HashMap::new();
        let mut official_ids: Vec<String> = Vec::new();
        for (id, provider) in &rows.readable {
            cards_by_id.insert(id.clone());
            let trimmed_name = provider.name.trim();
            if !trimmed_name.is_empty() {
                *name_counts.entry(trimmed_name.to_string()).or_insert(0) += 1;
                name_to_id.insert(trimmed_name.to_string(), id.clone());
            }
            if provider.category.as_deref() == Some("official") {
                official_ids.push(id.clone());
            }
        }
        let unique_card_id_by_name = name_to_id
            .into_iter()
            .filter(|(name, _)| name_counts.get(name).copied() == Some(1))
            .collect();
        let unique_official_card_id = (official_ids.len() == 1).then(|| official_ids.remove(0));
        Ok(Self {
            cards_by_id,
            unique_card_id_by_name,
            unique_official_card_id,
            live_byok_names,
        })
    }

    pub(crate) fn resolve_byok_candidate(
        &self,
        candidate: &str,
        allow_direct_name: bool,
    ) -> Option<String> {
        if self.cards_by_id.contains(candidate) {
            return Some(candidate.to_string());
        }
        if let Some(id) = self.unique_card_id_by_name.get(candidate) {
            return Some(id.clone());
        }
        if allow_direct_name || self.live_byok_names.contains(candidate) {
            return Some(candidate.to_string());
        }
        None
    }

    pub(crate) fn resolve_official(&self, label: Option<&str>) -> String {
        if let Some(id) = &self.unique_official_card_id {
            return id.clone();
        }
        label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("GitHub Copilot")
            .to_string()
    }
}

/// 从 `session.usage_record` 事件中提取官方 Copilot 元数据（返回官方标签）。
pub(crate) fn extract_official_copilot_label(usage: &Value) -> Option<String> {
    let is_byok = usage.get("isByok").and_then(Value::as_bool);
    let provider = usage.get("provider");
    let kind = provider
        .and_then(|p| p.get("kind"))
        .and_then(Value::as_str)
        .map(str::trim);
    let label = provider
        .and_then(|p| p.get("label"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if kind.is_some_and(|k| k.eq_ignore_ascii_case("copilot"))
        || label.is_some()
        || is_byok == Some(false)
    {
        return Some(label.unwrap_or("GitHub Copilot").to_string());
    }
    None
}

/// 会话里换模型的事件带出的新选择。
fn selection_of(event: &Value) -> Option<&str> {
    let data = &event["data"];
    match event["type"].as_str()? {
        "session.start" | "session.resume" => data["selectedModel"].as_str(),
        "session.model_change" => data["newModel"].as_str(),
        _ => None,
    }
}

struct Record {
    request: String,
    provider_id: String,
    model: String,
    request_model: String,
    usage: TokenUsage,
    created_ms: i64,
    latency_ms: i64,
    first_token_ms: Option<i64>,
}

fn record_of(
    session: &str,
    event: &Value,
    selected: Option<&str>,
    resolver: &CopilotProviderResolver,
) -> Option<Record> {
    if event["type"] != "session.usage_record" {
        return None;
    }
    let usage = &event["data"]["usage"];
    let count = |field: &str| usage[field].as_u64().unwrap_or(0);
    let detail = |kind: &str| {
        usage
            .pointer("/copilotUsage/tokenDetails")
            .and_then(Value::as_array)?
            .iter()
            .find(|item| item["tokenType"] == kind)?["tokenCount"]
            .as_u64()
    };
    let cache_read = detail("cache_read").unwrap_or_else(|| count("cacheReadTokens"));
    let cache_write = detail("cache_write").unwrap_or_else(|| count("cacheWriteTokens"));
    let input = detail("input").unwrap_or_else(|| {
        count("inputTokens")
            .saturating_sub(cache_read)
            .saturating_sub(cache_write)
    });
    let output = detail("output").unwrap_or_else(|| count("outputTokens"));
    if input == 0 && output == 0 && cache_read == 0 && cache_write == 0 {
        return None;
    }
    let clamp = |value: u64| value.min(u32::MAX as u64) as u32;
    let raw_usage_model = usage["model"]
        .as_str()
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .unwrap_or("unknown");
    let (usage_prov, model, usage_explicit) =
        match parse_session_model_provider(raw_usage_model) {
            Some((prov, actual_model, explicit)) => {
                (Some(prov), actual_model.to_string(), explicit)
            }
            None => (None, raw_usage_model.to_string(), false),
        };
    let request_model = raw_usage_model.to_string();
    let is_byok = usage.get("isByok").and_then(Value::as_bool);
    let selected_parsed = selected.and_then(parse_session_model_provider);
    let byok_candidate = usage_prov
        .map(|prov| (prov, usage_explicit))
        .or_else(|| selected_parsed.map(|(prov, _, explicit)| (prov, explicit)));
    let provider_id = if let Some((cand, explicit)) = byok_candidate {
        let allow_direct = explicit || usage_prov.is_some() || is_byok == Some(true);
        resolver
            .resolve_byok_candidate(cand, allow_direct)
            .unwrap_or_else(|| SESSION_PROVIDER_ID.to_string())
    } else if let Some(label) = extract_official_copilot_label(usage) {
        resolver.resolve_official(Some(&label))
    } else {
        SESSION_PROVIDER_ID.to_string()
    };
    let identity = event["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .or_else(|| {
            usage
                .pointer("/accounting/sequence")
                .and_then(Value::as_u64)
                .map(|sequence| format!("seq{sequence}"))
        })?;
    let created_ms = event["timestamp"]
        .as_str()
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .map(|time| time.timestamp_millis())?;
    let first_token_ms = usage["timeToFirstTokenMs"]
        .as_f64()
        .filter(|ms| *ms > 0.0)
        .map(|ms| ms.round() as i64);
    Some(Record {
        // 去重键不含供应商：老记录不会因为归属规则变化重新导入。
        request: format!("copilot:{session}:{identity}"),
        provider_id,
        usage: TokenUsage {
            input_tokens: clamp(input),
            output_tokens: clamp(output),
            cache_read_tokens: clamp(cache_read),
            cache_creation_tokens: clamp(cache_write),
            cache_creation_1h_tokens: 0,
            model: Some(model.clone()),
            message_id: None,
        },
        model,
        request_model,
        created_ms,
        latency_ms: usage["duration"].as_i64().unwrap_or(0).max(0),
        first_token_ms,
    })
}

fn sync_file(
    db: &Database,
    path: &Path,
    session: &str,
    key: &str,
    modified: i64,
    resolver: &CopilotProviderResolver,
) -> Result<SessionSyncResult, AppError> {
    let file = fs::File::open(path).map_err(|error| AppError::io(path, error))?;
    let mut reader = BufReader::new(file);
    let mut buffer = Vec::new();
    let mut bytes = 0i64;
    let mut records = Vec::new();
    let mut selected: Option<String> = None;
    let mut result = SessionSyncResult {
        files_scanned: 1,
        ..Default::default()
    };
    loop {
        buffer.clear();
        let size = reader
            .read_until(b'\n', &mut buffer)
            .map_err(|error| AppError::io(path, error))?;
        if size == 0 {
            break;
        }
        // A live writer may have flushed only part of its last record. Retry it next round.
        if buffer.last() != Some(&b'\n') {
            break;
        }
        bytes += size as i64;
        let Ok(event) = serde_json::from_slice::<Value>(&buffer) else {
            continue;
        };
        if let Some(model) = selection_of(&event) {
            selected = Some(model.to_string());
            continue;
        }
        if let Some(record) = record_of(session, &event, selected.as_deref(), resolver) {
            records.push(record);
        }
    }
    let mut conn = lock_conn!(db.conn);
    let tx = conn.transaction()?;
    for record in records {
        // Permanent receipts prevent re-import after log pruning.
        if tx.execute(
            "INSERT OR IGNORE INTO session_usage_dedup (data_source, request_id, semantic_id, has_entry_id) VALUES ('copilot_session', ?1, ?1, 1)",
            [&record.request],
        )? == 0
        {
            result.skipped += 1;
            continue;
        }
        let amounts = cost_columns(
            "copilot",
            &record.usage,
            find_model_pricing(&tx, &record.model).as_ref(),
            Decimal::ONE,
        );
        tx.execute(
            "INSERT OR IGNORE INTO proxy_request_logs (
            request_id, provider_id, app_type, model, request_model, input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
            latency_ms, first_token_ms, status_code, session_id, provider_type, is_streaming, cost_multiplier, created_at, data_source, input_token_semantics
        ) VALUES (?1, ?17, 'copilot', ?2, ?18, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?15, ?16, 200, ?12, 'copilot_session', 1, '1', ?13, 'copilot_session', ?14)",
            rusqlite::params![
                record.request,
                record.model,
                record.usage.input_tokens,
                record.usage.output_tokens,
                record.usage.cache_read_tokens,
                record.usage.cache_creation_tokens,
                amounts[0],
                amounts[1],
                amounts[2],
                amounts[3],
                amounts[4],
                session,
                record.created_ms / 1000,
                INPUT_TOKEN_SEMANTICS_FRESH,
                record.latency_ms,
                record.first_token_ms,
                record.provider_id,
                record.request_model
            ],
        )?;
        result.imported += 1;
    }
    update_sync_state_on_conn(&tx, key, modified, bytes)?;
    tx.commit()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write_session(root: &Path, events: &[Value]) -> std::path::PathBuf {
        let dir = root.join("session-1");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.jsonl");
        fs::write(
            &path,
            events
                .iter()
                .map(|event| format!("{event}\n"))
                .collect::<String>(),
        )
        .unwrap();
        path
    }

    fn usage_event(id: &str, details: bool) -> Value {
        let mut usage = json!({
            "model":"gpt-5-mini","inputTokens":25301,"outputTokens":85,
            "cacheReadTokens":7680,"cacheWriteTokens":0,"duration":2988,"timeToFirstTokenMs":2906.8
        });
        if details {
            usage["copilotUsage"] = json!({"tokenDetails":[
                {"tokenType":"input","tokenCount":17621},
                {"tokenType":"cache_read","tokenCount":7680},
                {"tokenType":"cache_write","tokenCount":0},
                {"tokenType":"output","tokenCount":85}
            ]});
        }
        json!({"type":"session.usage_record","id":id,"timestamp":"2026-10-10T09:08:03.054Z","data":{"usage":usage}})
    }

    #[test]
    fn copilot_usage_imports_fresh_input_once() {
        let db = Database::memory().unwrap();
        let root = tempfile::tempdir().unwrap();
        write_session(
            root.path(),
            &[
                json!({"type":"user.message","timestamp":"2026-10-10T09:08:00.000Z","data":{"content":"hi"}}),
                usage_event("u1", true),
                usage_event("u2", false),
            ],
        );
        let result = sync_sessions(&db, root.path()).unwrap();
        assert_eq!(result.imported, 2);
        {
            let conn = db.conn.lock().unwrap();
            let mut stmt = conn
                .prepare("SELECT input_tokens, cache_read_tokens, output_tokens, latency_ms, first_token_ms, app_type, input_token_semantics FROM proxy_request_logs ORDER BY request_id")
                .unwrap();
            type Row = (i64, i64, i64, i64, Option<i64>, String, i64);
            let rows: Vec<Row> = stmt
                .query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            for row in &rows {
                assert_eq!(
                    row,
                    &(
                        17621,
                        7680,
                        85,
                        2988,
                        Some(2907),
                        "copilot".to_string(),
                        INPUT_TOKEN_SEMANTICS_FRESH
                    )
                );
            }
        }
        // Unchanged files are skipped; rewritten files never import the same record twice.
        assert_eq!(sync_sessions(&db, root.path()).unwrap().imported, 0);
        write_session(
            root.path(),
            &[
                usage_event("u1", true),
                usage_event("u2", false),
                usage_event("u3", true),
            ],
        );
        let result = sync_sessions(&db, root.path()).unwrap();
        assert_eq!((result.imported, result.skipped), (1, 2));
    }

    /// 用真实 Copilot CLI 跑出的数据目录核对会话和用量解析：
    /// `CCS_COPILOT_SMOKE_HOME=<COPILOT_HOME> cargo test --lib real_copilot_home -- --ignored`
    #[test]
    #[ignore]
    fn real_copilot_home_sessions_and_usage_parse() {
        let home = std::path::PathBuf::from(
            std::env::var_os("CCS_COPILOT_SMOKE_HOME").expect("CCS_COPILOT_SMOKE_HOME"),
        );
        let root = home.join("session-state");
        let db = Database::memory().unwrap();
        let result = sync_sessions(&db, &root).unwrap();
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(result.imported > 0);
        for entry in fs::read_dir(&root).unwrap().flatten() {
            let events = entry.path().join("events.jsonl");
            if !events.is_file() {
                continue;
            }
            let messages =
                crate::session_manager::providers::copilot::load_messages(&events).unwrap();
            assert!(messages.iter().any(|m| m.role == "user"));
            assert!(messages.iter().any(|m| m.role == "assistant"));
        }
    }

    #[test]
    fn copilot_usage_is_attributed_to_the_selected_byok_card() {
        let db = Database::memory().unwrap();
        let card = crate::provider::Provider::with_id(
            "deepseek".into(),
            "DeepSeek".into(),
            json!({"provider":{"baseUrl":"https://api.deepseek.com/v1"},"models":[{"id":"deepseek-v4"}]}),
            None,
        );
        db.save_provider(&AppType::Copilot, &card).unwrap();
        let root = tempfile::tempdir().unwrap();
        write_session(
            root.path(),
            &[
                json!({"type":"session.start","data":{"selectedModel":"deepseek/deepseek-v4"}}),
                usage_event("u1", true),
                json!({"type":"session.model_change","data":{"newModel":"gpt-5-mini"}}),
                usage_event("u2", true),
                json!({"type":"session.model_change","data":{"newModel":"ghost/x"}}),
                usage_event("u3", true),
                json!({"type":"session.model_change","data":{"newModel":"deepseek/deepseek-v4"}}),
                usage_event("u4", true),
            ],
        );
        assert_eq!(sync_sessions(&db, root.path()).unwrap().imported, 4);
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT request_id, provider_id FROM proxy_request_logs ORDER BY request_id")
            .unwrap();
        let rows: Vec<(String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            rows,
            [
                ("copilot:session-1:u1".to_string(), "deepseek".to_string()),
                (
                    "copilot:session-1:u2".to_string(),
                    SESSION_PROVIDER_ID.to_string()
                ),
                (
                    "copilot:session-1:u3".to_string(),
                    SESSION_PROVIDER_ID.to_string()
                ),
                ("copilot:session-1:u4".to_string(), "deepseek".to_string()),
            ]
        );
    }

    #[test]
    fn copilot_usage_ignores_partial_tail_and_empty_records() {
        let db = Database::memory().unwrap();
        let root = tempfile::tempdir().unwrap();
        let path = write_session(
            root.path(),
            &[
                json!({"type":"session.usage_record","id":"zero","timestamp":"2026-10-10T09:08:03.054Z","data":{"usage":{"model":"m"}}}),
            ],
        );
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str(&usage_event("partial", true).to_string());
        fs::write(&path, text).unwrap();
        assert_eq!(sync_sessions(&db, root.path()).unwrap().imported, 0);
    }

    #[test]
    #[serial_test::serial]
    fn copilot_customendpoint_byok_name_match_official_and_pricing_strip() {
        let _home = crate::test_support::TestHome::new();
        let _env = crate::test_support::EnvVars::new()
            .remove("COPILOT_HOME")
            .remove("COPILOT_PROVIDERS_CONFIG");
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO model_pricing (
                    model_id, display_name, input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
                 ) VALUES ('deepseek-flash', 'DeepSeek Flash', '2.0', '4.0', '0.5', '0')",
                [],
            )
            .unwrap();
        }
        // 保存一张按唯一名称匹配的 BYOK 卡与一张官方卡
        let unique_card = crate::provider::Provider::with_id(
            "card-uuid-1".into(),
            "公司提供-其他-李".into(),
            json!({"provider":{"baseUrl":"https://api.example.com/v1"},"models":[{"id":"deepseek-flash"}]}),
            None,
        );
        db.save_provider(&AppType::Copilot, &unique_card).unwrap();

        let root = tempfile::tempdir().unwrap();
        write_session(
            root.path(),
            &[
                // 1) customendpoint/<prov>/<model> 且无同名卡 -> 直存供应商名，model 剥离前缀并命中定价
                json!({"type":"session.start","data":{"selectedModel":"customendpoint/公司提供-其他/deepseek-flash"}}),
                json!({
                    "type":"session.usage_record",
                    "id":"e1",
                    "timestamp":"2026-12-20T09:00:00.000Z",
                    "data":{"usage":{
                        "model":"公司提供-其他/deepseek-flash",
                        "isByok":true,
                        "inputTokens":1_000_000,
                        "outputTokens":500_000,
                        "cacheReadTokens":0,
                        "cacheWriteTokens":0
                    }}
                }),
                // 2) 按唯一卡片名称匹配到 card-uuid-1
                json!({"type":"session.model_change","data":{"newModel":"customendpoint/公司提供-其他-李/deepseek-flash"}}),
                json!({
                    "type":"session.usage_record",
                    "id":"e2",
                    "timestamp":"2026-12-20T09:01:00.000Z",
                    "data":{"usage":{
                        "model":"公司提供-其他-李/deepseek-flash",
                        "isByok":true,
                        "inputTokens":1000,
                        "outputTokens":500,
                        "cacheReadTokens":0,
                        "cacheWriteTokens":0
                    }}
                }),
                // 3) 官方 Copilot 会话 -> 无官方卡时归属 "GitHub Copilot"
                json!({"type":"session.model_change","data":{"newModel":"auto"}}),
                json!({
                    "type":"session.usage_record",
                    "id":"e3",
                    "timestamp":"2026-12-20T09:02:00.000Z",
                    "data":{"usage":{
                        "model":"gpt-6-luna",
                        "isByok":false,
                        "provider":{"id":"copilot","kind":"copilot","label":"GitHub Copilot"},
                        "inputTokens":1000,
                        "outputTokens":200,
                        "cacheReadTokens":0,
                        "cacheWriteTokens":0
                    }}
                }),
            ],
        );
        let cursors = crate::services::session_usage::load_sync_cursors(&db).unwrap();
        assert_eq!(
            sync_sessions_with_cursors(&db, root.path(), &cursors)
                .unwrap()
                .imported,
            3
        );
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT request_id, provider_id, model, request_model, total_cost_usd
                 FROM proxy_request_logs ORDER BY request_id",
            )
            .unwrap();
        let rows: Vec<(String, String, String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(rows[0].1, "公司提供-其他");
        assert_eq!(rows[0].2, "deepseek-flash");
        assert_eq!(rows[0].3, "公司提供-其他/deepseek-flash");
        assert_eq!(rows[0].4.parse::<Decimal>().unwrap(), Decimal::from(4)); // 1M*2 + 0.5M*4 = 4
        assert_eq!(rows[1].1, "card-uuid-1");
        assert_eq!(rows[1].2, "deepseek-flash");
        assert_eq!(rows[2].1, "GitHub Copilot");
        assert_eq!(rows[2].2, "gpt-6-luna");
        drop(stmt);
        drop(conn);

        // 4) 当库中存在唯一官方卡时，新的官方事件归属到该官方卡 ID
        let mut official_card = crate::provider::Provider::with_id(
            "official-copilot-card".into(),
            "GitHub Copilot".into(),
            json!({}),
            None,
        );
        official_card.category = Some("official".to_string());
        db.save_provider(&AppType::Copilot, &official_card).unwrap();
        write_session(
            root.path(),
            &[
                json!({"type":"session.start","data":{"selectedModel":"auto"}}),
                json!({
                    "type":"session.usage_record",
                    "id":"e4",
                    "timestamp":"2026-12-20T09:03:00.000Z",
                    "data":{"usage":{
                        "model":"gpt-6-luna",
                        "isByok":false,
                        "provider":{"id":"copilot","kind":"copilot","label":"GitHub Copilot"},
                        "inputTokens":1000,
                        "outputTokens":200,
                        "cacheReadTokens":0,
                        "cacheWriteTokens":0
                    }}
                }),
            ],
        );
        let cursors = crate::services::session_usage::load_sync_cursors(&db).unwrap();
        assert_eq!(
            sync_sessions_with_cursors(&db, root.path(), &cursors)
                .unwrap()
                .imported,
            1
        );
        let conn = db.conn.lock().unwrap();
        let pid: String = conn
            .query_row(
                "SELECT provider_id FROM proxy_request_logs WHERE request_id = 'copilot:session-1:e4'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pid, "official-copilot-card");
    }
}
