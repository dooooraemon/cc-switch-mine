//! 确定性历史会话供应商归属的一次性幂等回填。
//!
//! 仅对具备 100% 唯一确定性线索的历史占位行（`_copilot_session` / `_session` /
//! `_codex_session` / `_agy_session`）执行明细表（`proxy_request_logs`）与日汇总表
//! （`usage_daily_rollups`）回填；无唯一线索的旧直连历史保持原样，不作猜测归属。

use crate::app_config::AppType;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::live::engine::DeviceStore;
use crate::live::project::agy::split_effort_marker;
use crate::mode::stack::{self, Decoded};
use crate::proxy::model_mapper::strip_one_m_suffix_for_upstream;
use crate::services::{
    session_usage_codex::normalize_codex_model,
    session_usage_copilot::{
        extract_official_copilot_label, parse_session_model_provider, CopilotProviderResolver,
    },
    sql_helpers::{
        is_cache_inclusive_app, INPUT_TOKEN_SEMANTICS_FRESH, INPUT_TOKEN_SEMANTICS_LEGACY,
        INPUT_TOKEN_SEMANTICS_TOTAL,
    },
    usage_stats::find_model_pricing,
};
use rusqlite::{params, Connection, OptionalExtension};
use rust_decimal::Decimal;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{BufRead, BufReader},
    path::Path,
    str::FromStr,
};

const DETERMINISTIC_PROVIDER_BACKFILL_FLAG: &str = "usage_deterministic_provider_backfill_v1";

fn is_session_placeholder_provider(provider_id: &str) -> bool {
    let trimmed = provider_id.trim();
    trimmed.is_empty()
        || matches!(
            trimmed,
            "_session"
                | "_codex_session"
                | "_agy_session"
                | "_copilot_session"
                | "_gemini_session"
                | "_opencode_session"
        )
}

#[derive(Debug, Clone)]
struct RollupRow {
    date: String,
    app_type: String,
    provider_id: String,
    model: String,
    request_model: String,
    pricing_model: String,
    request_count: i64,
    success_count: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_creation_tokens: i64,
    input_token_semantics: i64,
    total_cost_usd: String,
    avg_latency_ms: i64,
}

fn normalize_rollup_fresh_input(
    app_type: &str,
    input_tokens: i64,
    cache_read_tokens: i64,
    cache_creation_tokens: i64,
    semantics: i64,
) -> i64 {
    if semantics == INPUT_TOKEN_SEMANTICS_FRESH {
        return input_tokens;
    }
    if is_cache_inclusive_app(app_type) {
        if semantics == INPUT_TOKEN_SEMANTICS_TOTAL
            && input_tokens >= cache_read_tokens.saturating_add(cache_creation_tokens)
        {
            return input_tokens - cache_read_tokens - cache_creation_tokens;
        }
        if semantics == INPUT_TOKEN_SEMANTICS_LEGACY && input_tokens >= cache_read_tokens {
            return input_tokens - cache_read_tokens;
        }
    }
    input_tokens
}

fn calculate_rollup_cost_u64(
    conn: &Connection,
    pricing_lookup_model: &str,
    fresh_input: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_creation_tokens: i64,
) -> Option<Decimal> {
    let pricing = find_model_pricing(conn, pricing_lookup_model)?;
    let million = Decimal::from(1_000_000u64);
    let fresh_in = Decimal::from(fresh_input.max(0) as u64);
    let output = Decimal::from(output_tokens.max(0) as u64);
    let cache_read = Decimal::from(cache_read_tokens.max(0) as u64);
    let cache_creation = Decimal::from(cache_creation_tokens.max(0) as u64);
    Some(
        fresh_in * pricing.input_cost_per_million / million
            + output * pricing.output_cost_per_million / million
            + cache_read * pricing.cache_read_cost_per_million / million
            + cache_creation * pricing.cache_creation_cost_per_million / million,
    )
}

/// 安全迁移并合并单条 `usage_daily_rollups` 行到新主键：
/// - 源行与已存在的目标行均先按 `app_type + input_token_semantics` 归一为 fresh 输入量；
/// - 源行原成本为 0 且清洗后模型可查到定价时，直接用 `Decimal::from(u64)` 补算成本（避免 `u32` 截断）；
/// - 删除源行后合并写入目标主键，统一标记为 `INPUT_TOKEN_SEMANTICS_FRESH`。
fn migrate_rollup_row(
    conn: &Connection,
    src: &RollupRow,
    target_provider: &str,
    new_model: &str,
    new_request_model: &str,
    new_pricing_model: &str,
) -> Result<(), AppError> {
    let src_fresh_input = normalize_rollup_fresh_input(
        &src.app_type,
        src.input_tokens,
        src.cache_read_tokens,
        src.cache_creation_tokens,
        src.input_token_semantics,
    );
    let mut src_cost = Decimal::from_str(&src.total_cost_usd).unwrap_or(Decimal::ZERO);
    let has_usage = src_fresh_input > 0
        || src.output_tokens > 0
        || src.cache_read_tokens > 0
        || src.cache_creation_tokens > 0;
    if src_cost <= Decimal::ZERO && has_usage {
        let pricing_lookup = if !new_pricing_model.trim().is_empty() {
            new_pricing_model
        } else {
            new_model
        };
        if let Some(recalculated) = calculate_rollup_cost_u64(
            conn,
            pricing_lookup,
            src_fresh_input,
            src.output_tokens,
            src.cache_read_tokens,
            src.cache_creation_tokens,
        ) {
            src_cost = recalculated;
        }
    }

    conn.execute(
        "DELETE FROM usage_daily_rollups
         WHERE date = ?1 AND app_type = ?2 AND provider_id = ?3
           AND model = ?4 AND request_model = ?5 AND pricing_model = ?6",
        params![
            src.date,
            src.app_type,
            src.provider_id,
            src.model,
            src.request_model,
            src.pricing_model
        ],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;

    let existing: Option<RollupRow> = conn
        .query_row(
            "SELECT date, app_type, provider_id, model, request_model, pricing_model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, input_token_semantics,
                    total_cost_usd, avg_latency_ms
             FROM usage_daily_rollups
             WHERE date = ?1 AND app_type = ?2 AND provider_id = ?3
               AND model = ?4 AND request_model = ?5 AND pricing_model = ?6",
            params![
                src.date,
                src.app_type,
                target_provider,
                new_model,
                new_request_model,
                new_pricing_model
            ],
            row_to_rollup,
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))?;

    let (
        merged_req,
        merged_succ,
        merged_in,
        merged_out,
        merged_cr,
        merged_cc,
        merged_cost,
        merged_lat,
    ) = if let Some(existing) = existing {
        let existing_fresh_input = normalize_rollup_fresh_input(
            &existing.app_type,
            existing.input_tokens,
            existing.cache_read_tokens,
            existing.cache_creation_tokens,
            existing.input_token_semantics,
        );
        let existing_cost = Decimal::from_str(&existing.total_cost_usd).unwrap_or(Decimal::ZERO);
        let req = existing.request_count.saturating_add(src.request_count);
        let succ = existing.success_count.saturating_add(src.success_count);
        let input = existing_fresh_input.saturating_add(src_fresh_input);
        let output = existing.output_tokens.saturating_add(src.output_tokens);
        let cr = existing
            .cache_read_tokens
            .saturating_add(src.cache_read_tokens);
        let cc = existing
            .cache_creation_tokens
            .saturating_add(src.cache_creation_tokens);
        let cost = existing_cost + src_cost;
        let lat = if req > 0 {
            let weighted = i128::from(existing.avg_latency_ms)
                .saturating_mul(i128::from(existing.request_count))
                .saturating_add(
                    i128::from(src.avg_latency_ms).saturating_mul(i128::from(src.request_count)),
                );
            (weighted / i128::from(req)) as i64
        } else {
            0
        };
        (req, succ, input, output, cr, cc, cost, lat)
    } else {
        (
            src.request_count,
            src.success_count,
            src_fresh_input,
            src.output_tokens,
            src.cache_read_tokens,
            src.cache_creation_tokens,
            src_cost,
            src.avg_latency_ms,
        )
    };

    conn.execute(
        "INSERT OR REPLACE INTO usage_daily_rollups (
            date, app_type, provider_id, model, request_model, pricing_model,
            request_count, success_count, input_tokens, output_tokens,
            cache_read_tokens, cache_creation_tokens, input_token_semantics,
            total_cost_usd, avg_latency_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            src.date,
            src.app_type,
            target_provider,
            new_model,
            new_request_model,
            new_pricing_model,
            merged_req,
            merged_succ,
            merged_in,
            merged_out,
            merged_cr,
            merged_cc,
            INPUT_TOKEN_SEMANTICS_FRESH,
            merged_cost.to_string(),
            merged_lat
        ],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;

    Ok(())
}

fn row_to_rollup(row: &rusqlite::Row<'_>) -> rusqlite::Result<RollupRow> {
    use rusqlite::types::{FromSqlError, Type, ValueRef};

    let avg_latency_ms = match row.get_ref(14)? {
        ValueRef::Integer(v) => v,
        ValueRef::Real(v) => {
            if v.is_finite() {
                v.round() as i64
            } else {
                0
            }
        }
        ValueRef::Null => 0,
        ValueRef::Text(bytes) => {
            let text = std::str::from_utf8(bytes).map_err(|_| {
                rusqlite::Error::FromSqlConversionFailure(
                    14,
                    Type::Text,
                    Box::new(FromSqlError::InvalidType),
                )
            })?;
            let trimmed = text.trim();
            if let Ok(v) = trimmed.parse::<i64>() {
                v
            } else if let Ok(v) = trimmed.parse::<f64>() {
                if v.is_finite() {
                    v.round() as i64
                } else {
                    0
                }
            } else {
                return Err(rusqlite::Error::FromSqlConversionFailure(
                    14,
                    Type::Text,
                    Box::new(FromSqlError::InvalidType),
                ));
            }
        }
        other => {
            return Err(rusqlite::Error::FromSqlConversionFailure(
                14,
                other.data_type(),
                Box::new(FromSqlError::InvalidType),
            ));
        }
    };
    Ok(RollupRow {
        date: row.get(0)?,
        app_type: row.get(1)?,
        provider_id: row.get(2)?,
        model: row.get(3)?,
        request_model: row.get(4)?,
        pricing_model: row.get(5)?,
        request_count: row.get(6)?,
        success_count: row.get(7)?,
        input_tokens: row.get(8)?,
        output_tokens: row.get(9)?,
        cache_read_tokens: row.get(10)?,
        cache_creation_tokens: row.get(11)?,
        input_token_semantics: row.get(12)?,
        total_cost_usd: row.get(13)?,
        avg_latency_ms,
    })
}

fn is_safe_session_dir_name(session_id: &str) -> bool {
    let trimmed = session_id.trim();
    !trimmed.is_empty()
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
}

/// 仅按需读取指定 `session_id` 对应的 `<session_state_dir>/<session_id>/events.jsonl`，
/// 提取明确携带官方 Copilot 元数据的 `request_id -> label` 映射。
fn scan_copilot_official_events(
    session_state_dir: &Path,
    session_ids: &[String],
) -> HashMap<String, String> {
    let mut official_by_request = HashMap::new();
    for session_id in session_ids {
        if !is_safe_session_dir_name(session_id) {
            continue;
        }
        let path = session_state_dir.join(session_id).join("events.jsonl");
        let Ok(file) = fs::File::open(&path) else {
            continue;
        };
        let mut reader = BufReader::new(file);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let Ok(read) = reader.read_until(b'\n', &mut buf) else {
                break;
            };
            if read == 0 {
                break;
            }
            let Ok(event) = serde_json::from_slice::<Value>(&buf) else {
                continue;
            };
            if event["type"] != "session.usage_record" {
                continue;
            }
            let usage = &event["data"]["usage"];
            if usage["model"]
                .as_str()
                .and_then(parse_session_model_provider)
                .is_some()
            {
                continue;
            }
            let Some(label) = extract_official_copilot_label(usage) else {
                continue;
            };
            let Some(identity) = event["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    usage
                        .pointer("/accounting/sequence")
                        .and_then(Value::as_u64)
                        .map(|sequence| format!("seq{sequence}"))
                })
            else {
                continue;
            };
            official_by_request.insert(format!("copilot:{session_id}:{identity}"), label);
        }
    }
    official_by_request
}

fn decode_stack_backfill(
    app_type: &str,
    model: &str,
    request_model: Option<&str>,
    claude_keys: &BTreeMap<String, String>,
    codex_keys: &BTreeMap<String, String>,
    agy_keys: &BTreeMap<String, String>,
) -> Option<(String, String, String)> {
    let candidates = [request_model, Some(model)];
    match app_type {
        "claude" => {
            for cand in candidates.into_iter().flatten() {
                let trimmed = cand.trim();
                if let Decoded::Stack {
                    key,
                    model: decoded,
                    ..
                } = stack::decode(&AppType::Claude, trimmed)
                {
                    let provider_id = claude_keys.get(key)?;
                    let decoded_clean = strip_one_m_suffix_for_upstream(decoded).trim().to_string();
                    let clean_model = if matches!(
                        stack::decode(&AppType::Claude, model.trim()),
                        Decoded::Plain
                    ) && !model.trim().is_empty()
                        && !model.trim().eq_ignore_ascii_case("unknown")
                    {
                        model.to_string()
                    } else {
                        decoded_clean
                    };
                    return Some((provider_id.clone(), clean_model, trimmed.to_string()));
                }
            }
            None
        }
        "codex" => {
            for cand in candidates.into_iter().flatten() {
                let trimmed = cand.trim();
                if let Decoded::Stack {
                    key,
                    model: decoded,
                    ..
                } = stack::decode(&AppType::Codex, trimmed)
                {
                    let provider_id = codex_keys.get(key)?;
                    let clean_model = normalize_codex_model(decoded);
                    return Some((provider_id.clone(), clean_model, trimmed.to_string()));
                }
            }
            None
        }
        "agy" => {
            for cand in candidates.into_iter().flatten() {
                let trimmed = cand.trim();
                if let Decoded::Stack {
                    key,
                    model: decoded,
                    ..
                } = stack::decode(&AppType::Agy, trimmed)
                {
                    let provider_id = agy_keys.get(key)?;
                    let clean_model = split_effort_marker(decoded)
                        .map_or(decoded, |(base, _)| base)
                        .to_string();
                    return Some((provider_id.clone(), clean_model, trimmed.to_string()));
                }
            }
            None
        }
        _ => None,
    }
}

fn clean_stack_pricing_model(app_type: &str, pricing_model: &str, clean_model: &str) -> String {
    let trimmed = pricing_model.trim();
    if trimmed.is_empty() {
        return pricing_model.to_string();
    }
    let app = match app_type {
        "claude" => AppType::Claude,
        "codex" => AppType::Codex,
        "agy" => AppType::Agy,
        _ => return pricing_model.to_string(),
    };
    if matches!(stack::decode(&app, trimmed), Decoded::Stack { .. }) {
        clean_model.to_string()
    } else {
        pricing_model.to_string()
    }
}

impl Database {
    /// 对历史占位会话行（明细与日汇总）执行一次性幂等确定性供应商归属回填。
    ///
    /// 入口第一步先查 `settings["usage_deterministic_provider_backfill_v1"] == "done"`，
    /// 已完成时立即返回 `Ok(0)`，零磁盘文件读取。
    pub(crate) fn backfill_deterministic_session_providers(&self) -> Result<u64, AppError> {
        if self
            .get_setting(DETERMINISTIC_PROVIDER_BACKFILL_FLAG)?
            .as_deref()
            == Some("done")
        {
            return Ok(0);
        }

        // 拿连接锁前按需预加载：只查库中待核对 `_copilot_session` 无斜杠明细对应的 session_id
        let copilot_sessions_to_scan: Vec<String> = {
            let conn = lock_conn!(self.conn);
            let mut stmt = conn
                .prepare(
                    "SELECT DISTINCT session_id FROM proxy_request_logs
                     WHERE app_type = 'copilot'
                       AND provider_id = '_copilot_session'
                       AND instr(model, '/') = 0
                       AND session_id IS NOT NULL
                       AND TRIM(session_id) <> ''",
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| AppError::Database(e.to_string()))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| AppError::Database(e.to_string()))?
        };

        let copilot_official_events = if copilot_sessions_to_scan.is_empty() {
            HashMap::new()
        } else {
            scan_copilot_official_events(
                &crate::copilot_config::session_state_dir(),
                &copilot_sessions_to_scan,
            )
        };

        let store = DeviceStore::for_device();
        let claude_stack_keys = crate::mode::state::stack(&store, AppType::Claude.as_str())
            .map(|stack| stack.keys)
            .unwrap_or_default();
        let codex_stack_keys = crate::mode::state::stack(&store, AppType::Codex.as_str())
            .map(|stack| stack.keys)
            .unwrap_or_default();
        let agy_stack_keys = crate::mode::state::stack(&store, AppType::Agy.as_str())
            .map(|stack| stack.keys)
            .unwrap_or_default();
        let agy_current_proxy_route =
            match crate::mode::state::mode_state(&store, AppType::Agy.as_str())
                .unwrap_or_default()
                .proxy_route
            {
                Some(route)
                    if !is_session_placeholder_provider(&route)
                        && self.provider_exists(&route, &AppType::Agy)? =>
                {
                    Some(route)
                }
                _ => None,
            };
        let copilot_resolver = CopilotProviderResolver::load(self)?;

        let conn = lock_conn!(self.conn);
        Database::in_savepoint(&conn, "deterministic_provider_backfill", || {
            let already_done: Option<String> = conn
                .query_row(
                    "SELECT value FROM settings WHERE key = ?1",
                    [DETERMINISTIC_PROVIDER_BACKFILL_FLAG],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| AppError::Database(e.to_string()))?;
            if already_done.as_deref() == Some("done") {
                return Ok(0);
            }

            let mut updated = 0u64;

            // 规则 1：Copilot `<供应商>/<模型>` 明细与汇总回填
            {
                let mut stmt = conn
                    .prepare(
                        "SELECT request_id, model, request_model, pricing_model
                         FROM proxy_request_logs
                         WHERE app_type = 'copilot'
                           AND provider_id = '_copilot_session'
                           AND (instr(model, '/') > 0 OR instr(COALESCE(request_model, ''), '/') > 0)",
                    )
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let rows: Vec<(String, String, Option<String>, Option<String>)> = stmt
                    .query_map([], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })
                    .map_err(|e| AppError::Database(e.to_string()))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| AppError::Database(e.to_string()))?;
                for (request_id, model, request_model, pricing_model) in rows {
                    let parsed = request_model
                        .as_deref()
                        .and_then(|rm| parse_session_model_provider(rm).map(|p| (rm, p)))
                        .or_else(|| {
                            parse_session_model_provider(&model).map(|p| (model.as_str(), p))
                        });
                    let Some((raw_source, (prov, actual_model, _))) = parsed else {
                        continue;
                    };
                    let Some(target_provider) = copilot_resolver.resolve_byok_candidate(prov, true)
                    else {
                        continue;
                    };
                    let new_pricing_model = pricing_model.map(|pm| {
                        if parse_session_model_provider(&pm).is_some() {
                            actual_model.to_string()
                        } else {
                            pm
                        }
                    });
                    let changed = conn
                        .execute(
                            "UPDATE proxy_request_logs
                             SET provider_id = ?1, model = ?2, request_model = ?3, pricing_model = ?4
                             WHERE request_id = ?5",
                            params![
                                target_provider,
                                actual_model,
                                raw_source,
                                new_pricing_model,
                                request_id
                            ],
                        )
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    updated += changed as u64;
                }

                let mut rollup_stmt = conn
                    .prepare(
                        "SELECT date, app_type, provider_id, model, request_model, pricing_model,
                                request_count, success_count, input_tokens, output_tokens,
                                cache_read_tokens, cache_creation_tokens, input_token_semantics,
                                total_cost_usd, avg_latency_ms
                         FROM usage_daily_rollups
                         WHERE app_type = 'copilot'
                           AND provider_id = '_copilot_session'
                           AND (instr(model, '/') > 0 OR instr(request_model, '/') > 0)",
                    )
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let rollups: Vec<RollupRow> = rollup_stmt
                    .query_map([], row_to_rollup)
                    .map_err(|e| AppError::Database(e.to_string()))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| AppError::Database(e.to_string()))?;
                for row in rollups {
                    let parsed = parse_session_model_provider(&row.request_model)
                        .map(|p| (row.request_model.as_str(), p))
                        .or_else(|| {
                            parse_session_model_provider(&row.model)
                                .map(|p| (row.model.as_str(), p))
                        });
                    let Some((raw_source, (prov, actual_model, _))) = parsed else {
                        continue;
                    };
                    let Some(target_provider) = copilot_resolver.resolve_byok_candidate(prov, true)
                    else {
                        continue;
                    };
                    let new_pricing_model = if !row.pricing_model.trim().is_empty()
                        && parse_session_model_provider(&row.pricing_model).is_some()
                    {
                        actual_model.to_string()
                    } else {
                        row.pricing_model.clone()
                    };
                    migrate_rollup_row(
                        &conn,
                        &row,
                        &target_provider,
                        actual_model,
                        raw_source,
                        &new_pricing_model,
                    )?;
                    updated += 1;
                }
            }

            // 规则 2：Copilot 保留明细中的官方 `GitHub Copilot` 事件回填
            if !copilot_official_events.is_empty() {
                for (request_id, label) in &copilot_official_events {
                    let target_provider = copilot_resolver.resolve_official(Some(label));
                    let changed = conn
                        .execute(
                            "UPDATE proxy_request_logs
                             SET provider_id = ?1
                             WHERE request_id = ?2
                               AND app_type = 'copilot'
                               AND provider_id = '_copilot_session'",
                            params![target_provider, request_id],
                        )
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    updated += changed as u64;
                }
            }

            // 规则 3：Claude / Codex / Antigravity `ccs-*` 聚合前缀明细与汇总回填
            {
                let mut stmt = conn
                    .prepare(
                        "SELECT request_id, app_type, model, request_model, pricing_model
                         FROM proxy_request_logs
                         WHERE (
                             (app_type = 'claude' AND provider_id = '_session')
                             OR (app_type = 'codex' AND provider_id = '_codex_session')
                             OR (app_type = 'agy' AND provider_id = '_agy_session')
                         )
                           AND (model LIKE 'ccs-%' OR COALESCE(request_model, '') LIKE 'ccs-%')",
                    )
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let rows: Vec<(String, String, String, Option<String>, Option<String>)> = stmt
                    .query_map([], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    })
                    .map_err(|e| AppError::Database(e.to_string()))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| AppError::Database(e.to_string()))?;
                for (request_id, app_type, model, request_model, pricing_model) in rows {
                    let Some((target_provider, clean_model, kept_req)) = decode_stack_backfill(
                        &app_type,
                        &model,
                        request_model.as_deref(),
                        &claude_stack_keys,
                        &codex_stack_keys,
                        &agy_stack_keys,
                    ) else {
                        continue;
                    };
                    let new_pricing_model = pricing_model
                        .map(|pm| clean_stack_pricing_model(&app_type, &pm, &clean_model));
                    let changed = conn
                        .execute(
                            "UPDATE proxy_request_logs
                             SET provider_id = ?1, model = ?2, request_model = ?3, pricing_model = ?4
                             WHERE request_id = ?5",
                            params![
                                target_provider,
                                clean_model,
                                kept_req,
                                new_pricing_model,
                                request_id
                            ],
                        )
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    updated += changed as u64;
                }

                let mut rollup_stmt = conn
                    .prepare(
                        "SELECT date, app_type, provider_id, model, request_model, pricing_model,
                                request_count, success_count, input_tokens, output_tokens,
                                cache_read_tokens, cache_creation_tokens, input_token_semantics,
                                total_cost_usd, avg_latency_ms
                         FROM usage_daily_rollups
                         WHERE (
                             (app_type = 'claude' AND provider_id = '_session')
                             OR (app_type = 'codex' AND provider_id = '_codex_session')
                             OR (app_type = 'agy' AND provider_id = '_agy_session')
                         )
                           AND (model LIKE 'ccs-%' OR request_model LIKE 'ccs-%')",
                    )
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let rollups: Vec<RollupRow> = rollup_stmt
                    .query_map([], row_to_rollup)
                    .map_err(|e| AppError::Database(e.to_string()))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| AppError::Database(e.to_string()))?;
                for row in rollups {
                    let req_opt = (!row.request_model.trim().is_empty())
                        .then_some(row.request_model.as_str());
                    let Some((target_provider, clean_model, kept_req)) = decode_stack_backfill(
                        &row.app_type,
                        &row.model,
                        req_opt,
                        &claude_stack_keys,
                        &codex_stack_keys,
                        &agy_stack_keys,
                    ) else {
                        continue;
                    };
                    let new_pricing_model =
                        clean_stack_pricing_model(&row.app_type, &row.pricing_model, &clean_model);
                    migrate_rollup_row(
                        &conn,
                        &row,
                        &target_provider,
                        &clean_model,
                        &kept_req,
                        &new_pricing_model,
                    )?;
                    updated += 1;
                }
            }

            // 规则 4：Antigravity `@effort-*` / `@<level>` 唯一代理路由明细与汇总回填
            {
                let mut candidates: HashSet<String> = HashSet::new();
                {
                    let mut stmt = conn
                        .prepare(
                            "SELECT DISTINCT provider_id FROM proxy_request_logs
                             WHERE app_type = 'agy'
                               AND COALESCE(data_source, 'proxy') = 'proxy'",
                        )
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    let rows = stmt
                        .query_map([], |row| row.get::<_, String>(0))
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    for row in rows {
                        let pid = row.map_err(|e| AppError::Database(e.to_string()))?;
                        if !is_session_placeholder_provider(&pid) {
                            candidates.insert(pid);
                        }
                    }
                }
                {
                    let mut stmt = conn
                        .prepare(
                            "SELECT DISTINCT provider_id FROM usage_daily_rollups
                             WHERE app_type = 'agy'",
                        )
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    let rows = stmt
                        .query_map([], |row| row.get::<_, String>(0))
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    for row in rows {
                        let pid = row.map_err(|e| AppError::Database(e.to_string()))?;
                        if !is_session_placeholder_provider(&pid) {
                            candidates.insert(pid);
                        }
                    }
                }
                if let Some(route) = agy_current_proxy_route {
                    candidates.insert(route);
                }

                if candidates.len() == 1 {
                    if let Some(route_provider_id) = candidates.into_iter().next() {
                        let mut stmt = conn
                            .prepare(
                                "SELECT request_id, model, request_model, pricing_model
                                 FROM proxy_request_logs
                                 WHERE app_type = 'agy'
                                   AND provider_id = '_agy_session'
                                   AND request_model IS NOT NULL
                                   AND instr(request_model, '@') > 0",
                            )
                            .map_err(|e| AppError::Database(e.to_string()))?;
                        let rows: Vec<(String, String, String, Option<String>)> = stmt
                            .query_map([], |row| {
                                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                            })
                            .map_err(|e| AppError::Database(e.to_string()))?
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| AppError::Database(e.to_string()))?;
                        for (request_id, model, request_model, pricing_model) in rows {
                            let req_trimmed = request_model.trim();
                            if !matches!(stack::decode(&AppType::Agy, req_trimmed), Decoded::Plain)
                            {
                                continue;
                            }
                            let Some((base_model, _)) = split_effort_marker(req_trimmed) else {
                                continue;
                            };
                            let clean_model = if model.trim().is_empty()
                                || model.trim().eq_ignore_ascii_case("unknown")
                                || split_effort_marker(model.trim()).is_some()
                            {
                                base_model.to_string()
                            } else {
                                model
                            };
                            let new_pricing_model = pricing_model.map(|pm| {
                                if split_effort_marker(pm.trim()).is_some() {
                                    base_model.to_string()
                                } else {
                                    pm
                                }
                            });
                            let changed = conn
                                .execute(
                                    "UPDATE proxy_request_logs
                                     SET provider_id = ?1, model = ?2, pricing_model = ?3
                                     WHERE request_id = ?4",
                                    params![
                                        route_provider_id,
                                        clean_model,
                                        new_pricing_model,
                                        request_id
                                    ],
                                )
                                .map_err(|e| AppError::Database(e.to_string()))?;
                            updated += changed as u64;
                        }

                        let mut rollup_stmt = conn
                            .prepare(
                                "SELECT date, app_type, provider_id, model, request_model, pricing_model,
                                        request_count, success_count, input_tokens, output_tokens,
                                        cache_read_tokens, cache_creation_tokens, input_token_semantics,
                                        total_cost_usd, avg_latency_ms
                                 FROM usage_daily_rollups
                                 WHERE app_type = 'agy'
                                   AND provider_id = '_agy_session'
                                   AND instr(request_model, '@') > 0",
                            )
                            .map_err(|e| AppError::Database(e.to_string()))?;
                        let rollups: Vec<RollupRow> = rollup_stmt
                            .query_map([], row_to_rollup)
                            .map_err(|e| AppError::Database(e.to_string()))?
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| AppError::Database(e.to_string()))?;
                        for row in rollups {
                            let req_trimmed = row.request_model.trim();
                            if !matches!(stack::decode(&AppType::Agy, req_trimmed), Decoded::Plain)
                            {
                                continue;
                            }
                            let Some((base_model, _)) = split_effort_marker(req_trimmed) else {
                                continue;
                            };
                            let clean_model = if row.model.trim().is_empty()
                                || row.model.trim().eq_ignore_ascii_case("unknown")
                                || split_effort_marker(row.model.trim()).is_some()
                            {
                                base_model.to_string()
                            } else {
                                row.model.clone()
                            };
                            let new_pricing_model =
                                if split_effort_marker(row.pricing_model.trim()).is_some() {
                                    base_model.to_string()
                                } else {
                                    row.pricing_model.clone()
                                };
                            migrate_rollup_row(
                                &conn,
                                &row,
                                &route_provider_id,
                                &clean_model,
                                &row.request_model,
                                &new_pricing_model,
                            )?;
                            updated += 1;
                        }
                    }
                }
            }

            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, 'done')",
                [DETERMINISTIC_PROVIDER_BACKFILL_FLAG],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

            Ok(updated)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use serde_json::json;

    #[test]
    #[serial_test::serial]
    fn deterministic_backfill_covers_all_four_rules_u64_rollup_and_idempotent_gate(
    ) -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let _env = crate::test_support::EnvVars::new()
            .remove("COPILOT_HOME")
            .remove("COPILOT_PROVIDERS_CONFIG");
        let db = Database::memory().unwrap();
        let store = DeviceStore::for_device();

        // 注册 Stack key（Claude / Codex / Agy）以及唯一 Agy 路由供应商
        let agy_route_card = Provider::with_id(
            "agy-route-only".into(),
            "Agy Route Only".into(),
            json!({}),
            None,
        );
        db.save_provider(&AppType::Agy, &agy_route_card).unwrap();
        crate::mode::state::update(&store, |live| {
            live.apps
                .entry("claude".to_string())
                .or_default()
                .stack
                .keys
                .insert("ds".to_string(), "claude-ds-card".to_string());
            live.apps
                .entry("codex".to_string())
                .or_default()
                .stack
                .keys
                .insert("gpt".to_string(), "codex-gpt-card".to_string());
            let agy = live.apps.entry("agy".to_string()).or_default();
            agy.stack
                .keys
                .insert("k1".to_string(), "agy-stack-card".to_string());
            agy.proxy_route = Some("agy-route-only".to_string());
        })
        .unwrap();

        // 构造一个 Copilot 官方会话文件供规则 2 按需读取
        let copilot_session_dir = crate::copilot_config::session_state_dir().join("sess-official");
        fs::create_dir_all(&copilot_session_dir).unwrap();
        fs::write(
            copilot_session_dir.join("events.jsonl"),
            format!(
                "{}\n",
                json!({
                    "type": "session.usage_record",
                    "id": "ev1",
                    "timestamp": "2026-12-20T08:00:00Z",
                    "data": {
                        "usage": {
                            "model": "gpt-6-luna",
                            "isByok": false,
                            "provider": {"id": "copilot", "kind": "copilot", "label": "GitHub Copilot"},
                            "inputTokens": 100,
                            "outputTokens": 20
                        }
                    }
                })
            ),
        )
        .unwrap();

        {
            let conn = lock_conn!(db.conn);
            // 插入模型定价
            conn.execute(
                "INSERT OR REPLACE INTO model_pricing (
                    model_id, display_name, input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
                 ) VALUES ('deepseek-flash', 'DeepSeek Flash', '2.0', '4.0', '0.5', '0')",
                [],
            )
            .unwrap();

            // 明细表测试数据：
            // 1) Copilot BYOK 带前缀 + 带前缀 pricing_model
            // 2) Copilot 官方无前缀明细（由 sess-official/events.jsonl 确认）
            // 3) Claude / Codex / Agy ccs-* 聚合前缀
            // 4) Agy 普通 @effort-high -> 回填 agy-route-only；未知 key 的 ccs-miss--model@effort-high -> 严禁被规则 4 误归属
            // 5) 无前缀旧直连 -> 保持 _session 原样
            conn.execute_batch(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, session_id, created_at, data_source
                 ) VALUES
                    ('cop-byok-1', '_copilot_session', 'copilot', '公司提供-其他/deepseek-flash', '公司提供-其他/deepseek-flash', '公司提供-其他/deepseek-flash', 1000, 100, 0, 0, '0', 100, 200, 's-byok', 1000, 'copilot_session'),
                    ('copilot:sess-official:ev1', '_copilot_session', 'copilot', 'gpt-6-luna', 'gpt-6-luna', NULL, 100, 20, 0, 0, '0', 100, 200, 'sess-official', 1000, 'copilot_session'),
                    ('cl-stack-1', '_session', 'claude', 'ccs-claude-ds--deepseek-flash', 'ccs-claude-ds--deepseek-flash[1m]', 'ccs-claude-ds--deepseek-flash', 100, 10, 0, 0, '0', 100, 200, 's1', 1000, 'session_log'),
                    ('cx-stack-1', '_codex_session', 'codex', 'ccs-gpt/gpt-5.4', 'ccs-gpt/gpt-5.4', 'ccs-gpt/gpt-5.4', 100, 10, 0, 0, '0', 100, 200, 's2', 1000, 'codex_session'),
                    ('ag-stack-1', '_agy_session', 'agy', 'ccs-k1--deepseek-flash@effort-high', 'ccs-k1--deepseek-flash@effort-high', 'ccs-k1--deepseek-flash@effort-high', 100, 10, 0, 0, '0', 100, 200, 's3', 1000, 'agy_session'),
                    ('ag-effort-1', '_agy_session', 'agy', 'gemini-4-carbon', 'gemini-4-carbon@effort-high', 'gemini-4-carbon@effort-high', 100, 10, 0, 0, '0', 100, 200, 's4', 1000, 'agy_session'),
                    ('ag-ccs-miss-effort', '_agy_session', 'agy', 'gemini-4-carbon', 'ccs-miss--gemini-4-carbon@effort-high', NULL, 100, 10, 0, 0, '0', 100, 200, 's5', 1000, 'agy_session'),
                    ('cl-old-direct', '_session', 'claude', 'deepseek-flash', 'deepseek-flash', NULL, 100, 10, 0, 0, '0', 100, 200, 's6', 1000, 'session_log');",
            )
            .unwrap();

            // 日汇总表测试数据：
            // 1) 超大 token（5_000_000_000 > u32::MAX）零成本 Copilot Rollup，验证 Decimal::from(u64) 补价无截断 + 与已有目标行 FRESH 合并
            // 2) avg_latency_ms 显式写入带小数的 REAL（100.6 / 200.4），验证与真实库 AVG(latency_ms) 的 SQLite REAL 存储兼容
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model, request_model, pricing_model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, input_token_semantics,
                    total_cost_usd, avg_latency_ms
                 ) VALUES
                    ('2026-10-16', 'copilot', '公司提供-其他', 'deepseek-flash', '公司提供-其他/deepseek-flash', 'deepseek-flash',
                     2, 2, 1000000, 0, 0, 0, ?1, '2.0', 100.6),
                    ('2026-10-16', 'copilot', '_copilot_session', '公司提供-其他/deepseek-flash', '公司提供-其他/deepseek-flash', '公司提供-其他/deepseek-flash',
                     3, 3, 5000000000, 0, 0, 0, ?1, '0', 200.4)",
                [INPUT_TOKEN_SEMANTICS_FRESH],
            )
            .unwrap();
        }

        let updated = db.backfill_deterministic_session_providers().unwrap();
        assert!(updated >= 7, "expected >=7 updated rows, got {updated}");

        {
            let conn = lock_conn!(db.conn);
            let row = |id: &str| -> (String, String, Option<String>, Option<String>) {
                conn.query_row(
                    "SELECT provider_id, model, request_model, pricing_model
                     FROM proxy_request_logs WHERE request_id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap()
            };
            assert_eq!(
                row("cop-byok-1"),
                (
                    "公司提供-其他".into(),
                    "deepseek-flash".into(),
                    Some("公司提供-其他/deepseek-flash".into()),
                    Some("deepseek-flash".into()),
                )
            );
            assert_eq!(row("copilot:sess-official:ev1").0, "GitHub Copilot");
            assert_eq!(
                row("cl-stack-1"),
                (
                    "claude-ds-card".into(),
                    "deepseek-flash".into(),
                    Some("ccs-claude-ds--deepseek-flash[1m]".into()),
                    Some("deepseek-flash".into()),
                )
            );
            assert_eq!(row("cx-stack-1").0, "codex-gpt-card");
            assert_eq!(row("cx-stack-1").1, "gpt-5.4");
            assert_eq!(row("cx-stack-1").3.as_deref(), Some("gpt-5.4"));
            assert_eq!(row("ag-stack-1").0, "agy-stack-card");
            assert_eq!(row("ag-stack-1").1, "deepseek-flash");
            assert_eq!(row("ag-effort-1").0, "agy-route-only");
            assert_eq!(row("ag-effort-1").3.as_deref(), Some("gemini-4-carbon"));
            // 严禁被规则 4 误归属
            assert_eq!(row("ag-ccs-miss-effort").0, "_agy_session");
            // 无前缀旧直连保持原样
            assert_eq!(row("cl-old-direct").0, "_session");

            // 验证大额 Rollup 合并与 u64 补价（2.0 + 5_000_000_000 * 2.0 / 1_000_000 = 10002.0）
            let (req_cnt, in_toks, sem, cost, avg_lat): (i64, i64, i64, String, i64) = conn
                .query_row(
                    "SELECT request_count, input_tokens, input_token_semantics, total_cost_usd, avg_latency_ms
                     FROM usage_daily_rollups
                     WHERE date = '2026-10-16' AND app_type = 'copilot' AND provider_id = '公司提供-其他' AND model = 'deepseek-flash'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .unwrap();
            assert_eq!(req_cnt, 5);
            assert_eq!(in_toks, 5_001_000_000);
            assert_eq!(sem, INPUT_TOKEN_SEMANTICS_FRESH);
            assert_eq!(cost.parse::<Decimal>().unwrap(), Decimal::from(10002));
            assert_eq!(avg_lat, (101 * 2 + 200 * 3) / 5);
        }

        // 二次调用快速门控幂等返回 0（零读盘，不再处理新塞入的行）
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, latency_ms, status_code, created_at, data_source
                 ) VALUES ('cop-late', '_copilot_session', 'copilot', '公司提供-其他/deepseek-flash', '公司提供-其他/deepseek-flash', 10, 5, 10, 200, 1000, 'copilot_session')",
                [],
            )
            .unwrap();
        }
        assert_eq!(db.backfill_deterministic_session_providers().unwrap(), 0);
        Ok(())
    }

    #[test]
    #[serial_test::serial]
    fn rule4_skips_effort_backfill_when_historical_rollups_have_multiple_agy_routes(
    ) -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let _env = crate::test_support::EnvVars::new()
            .remove("COPILOT_HOME")
            .remove("COPILOT_PROVIDERS_CONFIG");
        let db = Database::memory().unwrap();
        let store = DeviceStore::for_device();

        let route_new = Provider::with_id("route-new".into(), "Route New".into(), json!({}), None);
        db.save_provider(&AppType::Agy, &route_new).unwrap();
        crate::mode::state::update(&store, |live| {
            live.apps.entry("agy".to_string()).or_default().proxy_route =
                Some("route-new".to_string());
        })
        .unwrap();

        {
            let conn = lock_conn!(db.conn);
            // 30 天前的日汇总里存在另一历史路由卡 route-old -> 候选集 = {route-new, route-old} (len=2)
            conn.execute_batch(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model, request_model, pricing_model,
                    request_count, success_count, input_tokens, output_tokens,
                    input_token_semantics, total_cost_usd, avg_latency_ms
                 ) VALUES (
                    '2026-10-01', 'agy', 'route-old', 'gemini-4-carbon', '', '',
                    5, 5, 1000, 100, 2, '0.1', 50
                 );
                 INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, latency_ms, status_code, created_at, data_source
                 ) VALUES (
                    'agy-ambiguous-effort', '_agy_session', 'agy', 'gemini-4-carbon', 'gemini-4-carbon@effort-high',
                    100, 20, 100, 200, 1000, 'agy_session'
                 );",
            )
            .unwrap();
        }

        assert_eq!(db.backfill_deterministic_session_providers().unwrap(), 0);
        let conn = lock_conn!(db.conn);
        let pid: String = conn
            .query_row(
                "SELECT provider_id FROM proxy_request_logs WHERE request_id = 'agy-ambiguous-effort'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pid, "_agy_session");
        Ok(())
    }
}
