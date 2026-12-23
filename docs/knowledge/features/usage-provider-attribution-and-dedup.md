---
id: "FEATURE-USAGE-PROVIDER-ATTRIBUTION-DEDUP"
title: "用量统计供应商归属、跨源去重与确定性历史回填"
document_type: "feature"
status: "draft"
targets:
  - "ALL"
keywords:
  - "用量统计"
  - "供应商归属"
  - "provider attribution"
  - "会话日志"
  - "provider_switch_history"
  - "resolve_effective_timeline_state"
  - "op::DETACH"
  - "跨源去重"
  - "agy_session"
  - "resp_agy"
  - "TOTAL vs FRESH"
  - "ccs-* Stack 前缀"
  - "customendpoint"
  - "CopilotProviderResolver"
  - "resolve_key_profile_provider"
  - "backfill_deterministic_session_providers"
  - "usage_deterministic_provider_backfill_v1"
source_files:
  - "src-tauri/src/database/schema.rs"
  - "src-tauri/src/database/dao/providers.rs"
  - "src-tauri/src/database/mod.rs"
  - "src-tauri/src/mode/operation.rs"
  - "src-tauri/src/services/provider/live.rs"
  - "src-tauri/src/lib.rs"
  - "src-tauri/src/proxy/usage/parser.rs"
  - "src-tauri/src/proxy/handlers.rs"
  - "src-tauri/src/proxy/response_processor.rs"
  - "src-tauri/src/services/usage_stats.rs"
  - "src-tauri/src/services/usage_stats/tests.rs"
  - "src-tauri/src/services/session_usage_copilot.rs"
  - "src-tauri/src/services/session_usage.rs"
  - "src-tauri/src/services/session_usage_codex.rs"
  - "src-tauri/src/services/session_usage_codex/tests.rs"
  - "src-tauri/src/agy_config.rs"
  - "src-tauri/src/services/session_usage_agy.rs"
  - "src-tauri/src/services/usage_backfill.rs"
  - "src-tauri/src/services/mod.rs"
entry_symbols:
  - "provider_switch_history"
  - "ProviderTimelineEntry"
  - "resolve_effective_timeline_state"
  - "Database::record_provider_switch"
  - "Database::seed_provider_switch_baseline_if_empty"
  - "load_provider_timeline_on_conn"
  - "resolve_provider_at"
  - "commit_target"
  - "import_default_config"
  - "response_id"
  - "handle_agy_responses_to_chat_transform"
  - "create_usage_collector"
  - "spawn_log_usage"
  - "log_usage_internal"
  - "DEDUP_SESSION_SOURCES_SQL"
  - "normalize_agy_proxy_request_model_sql"
  - "session_proxy_model_match_sql"
  - "effective_usage_log_filter"
  - "effective_usage_log_filter_for_range"
  - "MATCHING_PROXY_USAGE_LOG_SQL"
  - "has_matching_proxy_usage_log"
  - "parse_session_model_provider"
  - "CopilotProviderResolver"
  - "extract_official_copilot_label"
  - "resolve_claude_session_attribution"
  - "resolve_codex_session_attribution"
  - "normalize_codex_model"
  - "profile_dir_name"
  - "resolve_key_profile_provider"
  - "Database::backfill_deterministic_session_providers"
  - "DETERMINISTIC_PROVIDER_BACKFILL_FLAG"
  - "migrate_rollup_row"
  - "calculate_rollup_cost_u64"
  - "row_to_rollup"
related_documents:
  - "../CATALOG.md"
  - "./provider-preset-and-edit-sync.md"
  - "./upstream-incremental-sync.md"
  - "../../agy-route-stack-design-zh.md"
last_verified: "2026-12-23"
source_revision: "91b03cb81+uncommitted"
verified_by: "project-docs 增量同步（子代理）"
verification_scope: "2026-12-23 静态源码核对全部 19 个改动/新增文件；单测（Rust 4,662 passed / 前端 3,251 passed）、pnpm typecheck、真实历史库隔离副本回填与四类应用端到端验证结论引用任务归档，本轮未重跑；Tauri 桌面 GUI 实机启动与真实生产库原地升级待验证"
invalidated_by:
  - "src-tauri/src/database/schema.rs"
  - "src-tauri/src/database/dao/providers.rs"
  - "src-tauri/src/mode/operation.rs"
  - "src-tauri/src/services/provider/live.rs"
  - "src-tauri/src/lib.rs"
  - "src-tauri/src/proxy/usage/parser.rs"
  - "src-tauri/src/proxy/handlers.rs"
  - "src-tauri/src/proxy/response_processor.rs"
  - "src-tauri/src/services/usage_stats.rs"
  - "src-tauri/src/services/session_usage_copilot.rs"
  - "src-tauri/src/services/session_usage.rs"
  - "src-tauri/src/services/session_usage_codex.rs"
  - "src-tauri/src/agy_config.rs"
  - "src-tauri/src/services/session_usage_agy.rs"
  - "src-tauri/src/services/usage_backfill.rs"
---

# 用量统计供应商归属、跨源去重与确定性历史回填

## 1. 一句话结论

通过新增生效供应商切换时间线表 `provider_switch_history`、打通 Antigravity OpenAI / OpenAI Responses 本地代理实时记账与 `TOTAL` vs `FRESH` 跨源指纹去重、升级四类客户端（Copilot CLI、Claude Code、Codex、Antigravity）会话导入器的分层归属规则，以及在应用启动期执行一次性幂等确定性历史回填，消除用量统计中大量请求落入占位符（`_session` / `_codex_session` / `_agy_session` / `_copilot_session`，前端展示为“会话日志”）的问题，同时保证零双算、零串账与存量旧直连零误改。

## 2. 目标与边界

### 2.1 功能目标
- **生效供应商切换时间线（按请求时刻归属）**：通过 `provider_switch_history` 持久化非累加式应用的真实生效供应商变化，严格按 `app_type.spec().route_mode && mode.is_proxy() && mode.attached` 区分代理接管与退出 CC Switch（`op::DETACH`）回退直连，使直连模式与无前缀会话导入能按请求 `created_at` 精确归属。
- **Antigravity OpenAI / Responses 代理实时记账与跨源去重**：补齐 `handle_agy_responses_to_chat_transform` 流式与非流式用量落库、过滤合成占位 ID `"resp_agy"` 防主键碰撞、在 `log_usage_internal` 放行有计费 Token 的无 `request_id` 代理行，并将 `'agy_session'` 纳入 `usage_stats` 与 `session_usage_agy` 跨源去重（对齐代理 `TOTAL` 与会话 `FRESH` 输入口径，同时保护 `genai` `agy:*` 步骤不被误杀）。
- **四类客户端会话导入器供应商归属升级**：
  - Claude Code / Codex / Antigravity 解码 `ccs-*` Stack 前缀并严禁未知 key / `Malformed` 穿透回落时间线；
  - Copilot CLI 兼容三段式 `customendpoint/<prov>/<model>`、两段式 `<prov>/<model>` 与官方 `GitHub Copilot` 元数据，并剥离 `model` 供应商前缀以命中 `model_pricing`；
  - Antigravity 识别独立 Key Profile 私有目录（同时兼容 `transcript_full.jsonl` 与 Windows `\\?\` 规范化 `.db` 路径）；
  - 四个会话导入器面向非 `#[serial]` 单测的 `#[cfg(test)]` 辅助入口保持纯内存隔离，不读取宿主 `DeviceStore` 或配置文件。
- **一次性幂等确定性历史回填**：在启动阶段仅对 100% 确定性线索的存量明细与日汇总执行回填与补价合并，兼容 SQLite `REAL` 型 `avg_latency_ms` 与超大 Token（`> u32::MAX`）`Decimal::from(u64)` 补价计算。

### 2.2 非目标（不负责内容）
- **不对无唯一线索的历史旧直连数据做猜测回填**：建立 `provider_switch_history` 启动基线前的无前缀直连记录（且客户端日志不含上游 URL 或 API Key）保留为原 `_*session` 占位符，防止同网关多张兄弟卡间发生串账。
- **不修改既有表结构约束与 `SCHEMA_VERSION`**：仅幂等创建 `provider_switch_history` 表与索引，不改旧表列定义。
- **不覆盖绕过 CC Switch 的外部手动改盘**：若用户在 CC Switch 未运行期间直接用外部编辑器篡改客户端配置文件，时间线沿用上次登记的直连供应商，直至下次 `startup` 或通过界面切换重新打点。
- **不改动 `copilot_config::selected_provider_name` 原有契约**：三段式 `customendpoint/<prov>/<model>` 仅在会话导入专用函数 `parse_session_model_provider` 中解析。

## 3. 适用范围与归属矩阵

| 应用/链路 | 归属与去重条件 | 是否支持 | 核心入口符号 | 归属优先级与关键差异 | 依据 | 验证状态 |
|---|---|---|---|---|---|---|
| 切换时间线（Claude / Codex / Agy / Claude Desktop） | 非累加式应用；`effective_proxy = route_mode && mode.is_proxy() && mode.attached` | 是 | `resolve_effective_timeline_state`、`Database::record_provider_switch`、`Database::seed_provider_switch_baseline_if_empty`、`commit_target`、`import_default_config` | `effective_proxy == true` 记 `(proxy_route, "stack"/"proxy")`；`op::DETACH` 或直连记 `(Purpose::Direct, "direct")`；首条基线取启动当前时间戳，早于基线返回 `None` | `database/dao/providers.rs`、`mode/operation.rs`、`services/provider/live.rs`、`lib.rs` | 静态核对；归档单测与端到端验证通过 |
| Antigravity OpenAI / Responses 代理 | `wireProtocol == "openai"`（含 `openai_responses` 转换）且 `usage.has_billable_tokens()` | 是 | `handle_agy_responses_to_chat_transform`、`response_id`、`log_usage_internal`、`effective_usage_log_filter`、`has_matching_proxy_usage_log` | 过滤 `"resp_agy"` 退化 UUID v4；`proxy`（`TOTAL`）与 `agy_session`（`FRESH`）按 `fresh_input_sql`、剥离 `ccs-<key>--` / `@effort-*` 与 `request_id NOT LIKE 'agy:%'` 跨源去重 | `proxy/usage/parser.rs`、`proxy/handlers.rs`、`proxy/response_processor.rs`、`services/usage_stats.rs` | 静态核对；归档单测与回环代理端到端通过 |
| Copilot CLI 会话导入 | `session.usage_record` 事件（BYOK 与官方） | 是 | `parse_session_model_provider`、`CopilotProviderResolver`、`extract_official_copilot_label`、`sync_copilot_usage` | ① BYOK（卡片 ID -> 唯一卡片名 -> 显式前缀/`isByok=true`/`live_byok_names` 直存名）；② 官方（唯一官方卡 ID -> `provider.label` 默认 `"GitHub Copilot"`）；③ `_copilot_session`；剥离前缀写 `model` 保留 `request_model` | `services/session_usage_copilot.rs` | 静态核对；归档单测与端到端通过 |
| Claude Code 会话导入 | `assistant` JSONL（含顶层 `requestedModel` 与 `message.model`） | 是 | `sync_claude_session_logs`、`resolve_claude_session_attribution`、`upsert_session_log_entry_on_conn_with_attribution` | ① `ccs-claude-<key>--<model>`（未知 key/`Malformed` 落 `_session`，禁止穿透时间线）；② `Decoded::Plain` 查时间线；③ `_session`；流式多块双向补全 `requested_model` | `services/session_usage.rs` | 静态核对；归档单测与端到端通过 |
| Codex 会话导入 | `rollout-*.jsonl`（含 `session_meta.payload.model_provider` 与 `raw_model`） | 是 | `CodexSyncPass`、`resolve_codex_session_attribution`、`normalize_codex_model`、`insert_codex_session_entry_on_conn` | ① `ccs-<key>/<model>`（未知 key/`Malformed` 落 `_codex_session`，禁止穿透）；② `Decoded::Plain` 查时间线并在 `direct && !unify_history` 下校验 `"openai"`/`"custom"` 桶一致性；③ `_codex_session` | `services/session_usage_codex.rs` | 静态核对；归档单测与端到端通过 |
| Antigravity 会话导入 | `transcript_full.jsonl` 与 `conversations/<id>.db` | 是 | `sync_agy_usage_from_files_with_cursors`、`import_records_with_cursor`、`agy_config::profile_dir_name`、`agy_config::resolve_key_profile_provider` | 先解 `ccs-<key>--` 与 `split_effort_marker` 并在 `fresh > 0` 执行跨源代理指纹去重；归属顺序：① Stack（禁止穿透）-> ② 独立 Key Profile 目录 -> ③ 时间线 -> ④ `_agy_session` | `agy_config.rs`、`services/session_usage_agy.rs` | 静态核对；归档单测与端到端通过 |
| 启动期确定性历史回填 | `settings["usage_deterministic_provider_backfill_v1"] != "done"` | 是 | `Database::backfill_deterministic_session_providers`、`migrate_rollup_row`、`calculate_rollup_cost_u64`、`row_to_rollup` | 规则 1 Copilot BYOK 前缀；规则 2 Copilot 官方事件；规则 3 三应用 `ccs-*`；规则 4 Agy 唯一路由卡 `@effort-*`（排除非 `Plain`）；完成后标 `"done"` 零读盘跳过 | `services/usage_backfill.rs`、`services/mod.rs`、`lib.rs` | 静态核对；归档单测与真实历史库隔离副本验证通过 |

## 4. 端到端执行链路

### 4.1 时间线打点与启动编排
1. **表结构准备**：`src-tauri/src/database/schema.rs` -> `Database::create_tables` 幂等创建 `provider_switch_history` 与索引 `idx_provider_switch_history_lookup`。
2. **运行时切换打点**：
   - `src-tauri/src/mode/operation.rs` -> `commit_target` 在更新指针、`state::update` 与 `mirror_proxy_flag` 后，对非累加式应用调用 `resolve_effective_timeline_state` 计算 `(in_use, mode_str)` 并调用 `Database::record_provider_switch`（同 `(provider_id, mode)` 幂等跳过，异常仅 `log::warn!` 不阻断写盘）。`op::DETACH` 将 `mode.attached` 置为 `false`，使 `effective_proxy` 变为 `false`，从而在时间线上准确切回 `(Purpose::Direct, "direct")`。
   - `src-tauri/src/services/provider/live.rs` -> `import_default_config` 在首次导入默认配置且当前不处于代理物理接管状态时，补记 `(Some(provider.id), "direct")`。
3. **启动顺序编排**：`src-tauri/src/lib.rs` -> `run` 在 `mode::controller::startup` 与旧启动器迁移完成后、启动定时 `rollup_and_prune` 与后台 `run_session_sync` 之前，异步获取 `session_usage::session_sync_mutex().lock().await`，再通过 `tauri::async_runtime::spawn_blocking` 串行执行：
   1. 以当前启动时刻 `Utc::now().timestamp()` 为 `Claude`、`Codex`、`Agy`、`ClaudeDesktop` 调用 `Database::seed_provider_switch_baseline_if_empty`（空表写入基线，不溯源覆盖历史）；
   2. 调用 `Database::backfill_deterministic_session_providers`；
   3. 若返回更新行数 `> 0`，追加调用 `Database::backfill_missing_usage_costs` 并触发 `usage_events::notify_log_recorded()` 刷新前端。

### 4.2 Antigravity OpenAI / Responses 代理记账与跨源去重
1. **代理记账**：
   - `src-tauri/src/proxy/handlers.rs` -> `handle_agy_responses_to_chat_transform`：流式分支通过 `response_processor::create_usage_collector(..., &OPENAI_PARSER_CONFIG)` 挂载到 `create_logged_passthrough_stream_with_terminal_hook`；非流式分支解析转换后的 `chat_body`，在 `usage.has_billable_tokens()` 满足时调用 `response_processor::spawn_log_usage`。
   - `src-tauri/src/proxy/usage/parser.rs` -> `response_id` 排除 `transform_agy_responses` 的合成占位值 `"resp_agy"`，避免多条无上游 `id` 的响应生成相同的 `message_id` 导致主键碰撞。
   - `src-tauri/src/proxy/response_processor.rs` -> `log_usage_internal` 对 `AppType::Agy` 保留 `usage.has_billable_tokens()` 门槛；`genai` 协议沿用确定性 `request_id = Some("agy:<session>:<step>")`，OpenAI / Responses 协议（`request_id = None`）走 `usage.dedup_request_id(dedup_scope)` 正常落库。
2. **三处跨源去重对齐**（`src-tauri/src/services/usage_stats.rs`）：
   - `DEDUP_SESSION_SOURCES_SQL` 纳入 `'agy_session'`；
   - `effective_usage_log_filter`（`EXISTS` 路径）、`effective_usage_log_filter_for_range`（`JOIN` 路径）与 `MATCHING_PROXY_USAGE_LOG_SQL` / `has_matching_proxy_usage_log`（导入期查重）三处保持同一语义：
     - 外层约束 `proxy.request_id NOT LIKE 'agy:%'`，防止 `genai` 确定性代理步骤误杀同 Token 的其他 `agy_session` 步骤；
     - 输入 Token 比对使用 `fresh_input_sql` 将 `proxy` 的 `INPUT_TOKEN_SEMANTICS_TOTAL` 归一化后再与 `agy_session` 的 `INPUT_TOKEN_SEMANTICS_FRESH` 匹配；
     - 放行 `agy_session` 在 `cache_creation_tokens = 0` 时的匹配；
     - 模型比对通过 `normalize_agy_proxy_request_model_sql` 剥离 `ccs-<key>--`、`@effort-<level>` / 旧版 `@low|@medium|@high|@xhigh|@max` 及命名空间前缀后与 `session_model` 忽略大小写匹配。

### 4.3 四类客户端会话导入器归属链路
1. **Copilot CLI**（`src-tauri/src/services/session_usage_copilot.rs`）：锁外构建 `CopilotProviderResolver`（`cards_by_id`、`unique_card_id_by_name`、`unique_official_card_id`、`live_byok_names`）；单条 `session.usage_record` 先以 `parse_session_model_provider` 解析 `usage.model` 与会话选型（`selectedModel` / `newModel`），剥离 `<prov>/` 前缀存入 `model` 以匹配定价表、`request_model` 保留原始值；依次按 BYOK 候选 -> 官方元数据（`extract_official_copilot_label` + `resolve_official`）-> `_copilot_session` 归属。
2. **Claude Code**（`src-tauri/src/services/session_usage.rs`）：锁外一次性读取 Claude `stack.keys`，流式多块解析双向补全 `ParsedAssistantUsage.requested_model`，事务内调 `load_provider_timeline_on_conn(&tx, "claude")`；`resolve_claude_session_attribution` 优先解码 `ccs-claude-*` 并通过 `strip_one_m_suffix_for_upstream` 清洗模型（未知 key / `Malformed` 直接归 `_session` 不穿透时间线），`Decoded::Plain` 按 `created_at` 查 `resolve_provider_at`，随后用 `effective_model` 计算 `DedupKey` 与 `session_costs_for_model`。
3. **Codex**（`src-tauri/src/services/session_usage_codex.rs`）：`ParsedCodexFile` 记录 `session_meta.payload.model_provider`，`ParsedTokenEvent` 与 `PendingUsageRecord` 在 `covered == true` 与 `push_unmatched_usage` 双分支保留 `raw_model`；`CodexSyncPass` 锁外预加载 `stack_keys`、`official_provider_ids`、`unify_history`，事务内加载时间线并由 `resolve_codex_session_attribution` 解析归属：优先 `ccs-<key>/<model>`（未知 key / `Malformed` 不穿透），`Decoded::Plain` 命中时间线时若 `entry.mode == "direct" && !unify_history` 则校验 `"openai"` / `"custom"` 桶一致性以防官方与第三方串账。
4. **Antigravity**（`src-tauri/src/agy_config.rs`、`src-tauri/src/services/session_usage_agy.rs`）：`sync_agy_usage_from_files_with_cursors` 在文件循环外一次性读取 `stack_keys` 与 `dir_to_id`（`profile_dir_name(id) -> id`），对每个文件调用 `agy_config::resolve_key_profile_provider`（双侧 `canonicalize` + `strip_prefix` + `strip_windows_verbatim_prefix` 回退，兼容 `transcript_full.jsonl` 与 Windows `\\?\` 规范化 `.db` 路径）；`import_records_with_cursor` 先解 `ccs-<key>--` 与 `split_effort_marker`，当 `fresh > 0` 时若 `!proxy_request_id_exists && has_matching_proxy_usage_log` 则跳过重复步骤，随后按 Stack（禁穿透）-> 独立 Key Profile 目录 -> 时间线 -> `_agy_session` 四级归属。

### 4.4 一次性幂等确定性历史回填
1. **零读盘快速门控**：`Database::backfill_deterministic_session_providers` 入口首先读取 `settings["usage_deterministic_provider_backfill_v1"]`（常量 `DETERMINISTIC_PROVIDER_BACKFILL_FLAG`），为 `"done"` 时直接返回 `Ok(0)`。
2. **按需锁外预读与事务保护**：仅当存在无斜杠的 `_copilot_session` 明细时，经 `is_safe_session_dir_name` 校验后按需读取对应 `<session_state_dir>/<session_id>/events.jsonl`（`scan_copilot_official_events`）；在 `Database::in_savepoint(&conn, "deterministic_provider_backfill", ...)` 内二次校验标记并顺序执行 4 条确定性回填规则，完成后写入 `'done'`。
3. **Rollup 安全迁移**：`row_to_rollup` 按 `ValueRef` 解析 `avg_latency_ms`（兼容 SQLite `AVG(latency_ms)` 产生的 `Real`、`Integer`、`Null` 与数值 `Text`）；`migrate_rollup_row` 通过 `normalize_rollup_fresh_input` 统一源行与目标行口径，零成本源行直接经 `calculate_rollup_cost_u64`（`Decimal::from(u64)`，规避 `u32` 溢出）补算费用，加权合并 `avg_latency_ms` 后以 `INPUT_TOKEN_SEMANTICS_FRESH` 落库。

## 5. 异常路径与关键约束

- **非重入锁约束**：所有会话导入器与回填路径在持有 `lock_conn!(db.conn)` 事务期间，严禁回调任何自加锁的 `Database` 方法；磁盘读取（`DeviceStore`、`copilot_config::get_providers`、`events.jsonl` 扫描）与 `CopilotProviderResolver` / `CodexSyncPass` / `dir_to_id` 构建必须在拿锁前完成，事务内统一使用 `load_provider_timeline_on_conn(&tx, ...)` 等 `&rusqlite::Connection` 接口。
- **`ccs-*` 禁穿透不变量**：Claude Code、Codex、Antigravity 中凡命中 `Decoded::Stack` 但 `stack_keys` 未找到映射或命中 `Decoded::Malformed` 的模型，一律落入对应 `_*session` 占位符，严禁穿透回落到独立 Key Profile 目录或切换时间线；历史回填规则 4 同样要求 `matches!(stack::decode(&AppType::Agy, req_trimmed), Decoded::Plain)` 才允许归属唯一路由卡。
- **`DETACH` 与路由回退安全**：`resolve_effective_timeline_state` 仅在 `route_mode && mode.is_proxy() && mode.attached` 且 `proxy_route` 存在于 `providers` 表时记录代理/聚合态，其余情形（含退出分离 `attached = false` 或路由卡已删除）统一回退 `Purpose::Direct` 与 `"direct"`。
- **并发与启动时序约束**：`lib.rs` 中必须持有 `session_sync_mutex().lock().await` 并在后台 `rollup_and_prune` 与 `run_session_sync` 启动前完成基线写入与一次性回填，避免并发写库竞争或在回填前误将历史占位记录归档或被新基线干扰。
- **单测纯内存隔离约束**：供非 `#[serial]` 并行单测共用的 `#[cfg(test)]` 辅助入口（`session_usage::sync_single_file` / `upsert_session_log_entry_on_conn`、`session_usage_codex::CodexSyncPass::load`、`session_usage_copilot::sync_sessions` / `CopilotProviderResolver::load_db_only`、`session_usage_agy::sync_agy_usage_from_files` / `import_records`）一律使用纯内存默认构造，不读宿主 `DeviceStore`、环境变量或配置目录；测试设备状态与配置目录的用例须加 `TestHome` + `#[serial_test::serial]`（Copilot 相关同时清理 `COPILOT_HOME` / `COPILOT_PROVIDERS_CONFIG`）并显式调用 `*_with_cursors` / `*_with_device_state` 入口。

## 6. 验证方法与待确认项

### 6.1 验证方法
- **全量校验命令**（以下实测结果引自任务归档 [03_收尾汇报.md](../../../TaskList/20261223-01-用量统计-供应商显示会话日志bug/03_收尾汇报.md)，本轮文档同步未重跑）：
  - `cargo test --manifest-path src-tauri/Cargo.toml`：归档记录 4,662 passed, 0 failed（lib 4,505 passed / 8 ignored + integration 157 passed）；
  - `pnpm test:unit`：归档记录 301 files / 3,251 passed；
  - `pnpm typecheck`：归档记录通过（零类型错误）。
- **核心定向回归单测**：
  - 时间线与 `DETACH`：`database::dao::providers::ensure_official_seed_tests::provider_switch_timeline_respects_baseline_detach_and_idempotency`
  - Antigravity 代理记账与防碰撞：`proxy::usage::parser::tests::openai_synthetic_resp_agy_id_is_ignored_to_prevent_pk_collision`、`proxy::response_processor::tests::agy_usage_is_logged_only_under_the_session_log_id`、`proxy::handlers::stack_tests::handle_agy_responses_transform_logs_non_stream_and_stream_usage`
  - 跨源去重：`services::usage_stats::tests::agy_cross_source_dedup_aligns_total_vs_fresh_and_preserves_genai_steps`
  - 四类会话导入器：`services::session_usage_copilot::tests::copilot_customendpoint_byok_name_match_official_and_pricing_strip`、`services::session_usage::tests::claude_stack_requested_model_no_fallthrough_and_timeline_attribution`、`services::session_usage_codex::tests::codex_stack_prefix_no_fallthrough_timeline_and_bucket_isolation`、`services::session_usage_agy::tests::agy_private_profile_db_only_no_stack_fallthrough_timeline_and_openai_dedup`
  - 确定性历史回填：`services::usage_backfill::tests::deterministic_backfill_covers_all_four_rules_u64_rollup_and_idempotent_gate`、`services::usage_backfill::tests::rule4_skips_effort_backfill_when_historical_rollups_have_multiple_agy_routes`
- **隔离副本与端到端验证**（引自任务归档）：真实历史库 `cc-switch.db` 隔离副本执行启动链路回填（第 1 次 `Ok(2867)`、第 2 次幂等 `Ok(0)`，Copilot 2,089 条 BYOK 明细与 21 行含 `REAL` 延迟日汇总及 Agy 757 条 `@effort-*` 全部回填，无唯一线索旧直连 0 条误改），以及 `TestHome` + 本地回环 `ProxyServer` 下四类应用新请求实时归属与跨源去重验证通过。

### 6.2 待确认项与残余风险
- **Tauri 桌面 GUI 实机启动与真实生产库原地升级待验证**：出于严禁测试直接改写用户生产 `cc-switch.db` 及禁止外发真实 API Key 的隔离红线，尚未执行打包后 Tauri WebView2 桌面实机启动、真实生产库原地一次性升级与前端界面视觉核验，需待用户安装新版本实际启动确认。
- **真实 `~/.copilot/session-state` 挂载下的无斜杠保留明细回填**：隔离副本验证期间清理了 `COPILOT_HOME`，故 3 条无斜杠 Copilot 保留明细未触达真实本地 `events.jsonl`；真实桌面首次启动时规则 2 将按需只读核对本地会话文件（若文件仍存在且为官方事件则自动归属，否则保留为会话日志）。
- **既有产品边界与残余风险**：升级建基线前的无前缀旧直连历史按策略继续保留为“会话日志”；绕过 CC Switch 直接手工修改客户端配置文件导致的直连变更无法被 `provider_switch_history` 实时感知。
