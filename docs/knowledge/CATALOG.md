---
id: "DOC-CATALOG"
title: "工程知识目录"
document_type: "catalog"
status: "draft"
targets:
  - "ALL"
keywords:
  - "目录"
  - "索引"
  - "知识库"
  - "文档路由"
source_files:
  - "docs/knowledge/README.md"
entry_symbols: []
related_documents:
  - "./README.md"
last_verified: "2027-01-02"
source_revision: "91331cd87+uncommitted"
verified_by: "project-docs 增量同步（子代理）"
verification_scope: "2027-01-02 仅增量静态核对；测试与回环捕获结论引用任务归档，本轮未重跑或进行真实公网网关、WSL CLI 版本读取及 GUI 手工点测"
invalidated_by:
  - "docs/knowledge/**"
---

# 工程知识目录

## 1. 用途

本文件是处理工程任务时的第一知识入口，只回答三个问题：

1. 当前主题应优先阅读哪几篇文档；
2. 文档适用于哪些平台、目标或模块范围；
3. 文档当前处于哪一级核验状态，哪些验证尚未执行。

未创建的 `planned` 条目使用行内代码路径表示，不建立无效 Markdown 链接。

## 2. 已落地文档

| ID | 文档 | 用途与关键词 | 适用范围 | 状态 | 最后核验 |
|---|---|---|---|---|---|
| `DOC-KNOWLEDGE-README` | [README.md](./README.md) | 知识库使用、状态与维护规范 | 通用 | `draft` | 2026-12-06 |
| `FEATURE-USAGE-PROVIDER-ATTRIBUTION-DEDUP` | [usage-provider-attribution-and-dedup.md](./features/usage-provider-attribution-and-dedup.md) | 用量统计供应商归属、跨源去重与确定性历史回填、`provider_switch_history`、`op::DETACH` 回退直连、Antigravity OpenAI/Responses 代理记账与 `resp_agy` 过滤、`TOTAL` vs `FRESH`、`agy_session`、`ccs-*` 禁穿透、`customendpoint`、`CopilotProviderResolver`、独立 Key Profile 归属、`backfill_deterministic_session_providers`、`REAL` 延迟与 `u64` Rollup 补价 | 通用（待 GUI 实机与生产库原地升级验证） | `draft` | 2026-12-23 |
| `FEATURE-MODEL-CONNECTIVITY-PROBE` | [model-connectivity-probe.md](./features/model-connectivity-probe.md) | Helium 与 `claude-opus-5-6` 候选、模型级最小推理连通性探测、`model_probe`、客户端请求伪装（`ProbeClientProfile`、`resolve_client_identity`、TTL 版本缓存与回退、Anthropic `CLAUDE_CODE_SYSTEM_IDENTITY` / `CLAUDE_CODE_BETA`、Agy `merge_provider_probe_headers`）、Agy 按 `wireProtocol`/`upstreamApiFormat` 提取目标、`resolve_responses_url`、卡片测试弹窗、测试可用模型、`commonProbeModels`、`useCommonProbeModelGroups` | 通用（待真实公网网关/WSL/GUI 实测） | `draft` | 2027-01-02 |
| `FEATURE-PROVIDER-PRESET-EDIT-SYNC` | [provider-preset-and-edit-sync.md](./features/provider-preset-and-edit-sync.md) | Opus 5.6（`claude-opus-5-6`）、Helium 顺序、路由、思考档位与定价；Flexem 预设（清单下发）、`gpt-6.3-astra`、`presets/manifest.json`、编辑页按预设同步、`ApplyPresetToEditDialog`、`presetRegistry`、`ANTHROPIC_MODEL`（全自动路径取消写入/已有值原样保留）、`syncClaudeConfigFromStackRows`、`UniversalProvider::to_claude_provider`、`claude_route_projection`、Antigravity 直连保真与 `upstreamApiFormat` | 通用 | `draft` | 2026-12-23 |
| `FEATURE-PRESET-MANIFEST-HOT-UPDATE` | [preset-manifest-hot-update.md](./features/preset-manifest-hot-update.md) | 预设清单热更新、`presets/manifest.json`（7 条 Flexem 预设、`2026.12.22.1`、Opus 5.6 替换）、`preset_sync`、ETag/304、版本仲裁、`presetRegistry`、`presets-updated` | 通用 | `draft` | 2026-12-22 |
| `FEATURE-SKILLS-SYNC-RESYNC-CONFLICT` | [skills-sync-and-resync-conflict.md](./features/skills-sync-and-resync-conflict.md) | Skills 按应用同步方式、`skillSyncMethodByApp`、`get_skill_sync_method_for_app`、重新同步同名冲突、`SkillsResyncConflictDialog`、`overwrite_resync_skill_conflicts` | 通用 | `draft` | 2026-12-13 |
| `FEATURE-VSCODE-CLI-DISCOVERY` | [vscode-cli-discovery-and-terminal-launch.md](./features/vscode-cli-discovery-and-terminal-launch.md) | VS Code / Insiders 插件 CLI 识别、`vscode_cli`、`copilot-runtime`、`copilot-shim` 过滤、托管保护（`Unmanaged`/禁止卸载）、终端自动定位（`CC_SWITCH_CLI_BIN`）、Scoop / NVM、指定副本升级、锁内重核、Scoop 归属；多源查询未完成 | 通用 | `draft` | 2026-12-19 |
| `FEATURE-UPSTREAM-INCREMENTAL-SYNC` | [upstream-incremental-sync.md](./features/upstream-incremental-sync.md) | 本地上游增量同步、Gemini Native、custom 写盘边界、Fast / 长上下文、MCP 扫描导入、导入后代理刷新、Standards / Spec 未过审、TestHome / WSL ignore、指定副本升级已局部补齐、多源版本查询缺口 | 本地适配；完整验收未通过 | `draft` | 2026-12-23 |

## 3. 计划补充路由（planned）

| 主题 | 计划路径 | 关联源码/模块范围 | 说明 |
|---|---|---|---|
| （按需登记，避免无意义空壳） | — | — | — |
