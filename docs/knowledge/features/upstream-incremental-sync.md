---
id: "FEATURE-UPSTREAM-INCREMENTAL-SYNC"
title: "本地上游增量同步能力与验收边界"
document_type: "feature"
status: "draft"
targets:
  - "ALL"
keywords:
  - "上游增量同步"
  - "Gemini Native"
  - "custom"
  - "pricing_tier"
  - "MCP 扫描导入"
  - "指定副本升级"
  - "多源版本查询"
  - "Standards"
  - "Spec"
source_files:
  - "src-tauri/src/proxy/providers/codex.rs"
  - "src-tauri/src/proxy/upstream_stream_mode.rs"
  - "src-tauri/src/codex_config.rs"
  - "src-tauri/src/services/provider/codex_direct.rs"
  - "src-tauri/src/live/project/agy.rs"
  - "src-tauri/src/services/agy_account/mod.rs"
  - "src-tauri/src/database/schema.rs"
  - "src-tauri/src/proxy/usage/codex_pricing.rs"
  - "src-tauri/src/session_manager/providers/claude.rs"
  - "src-tauri/src/services/session_usage_codex/tests.rs"
  - "src-tauri/src/commands/mcp.rs"
  - "src-tauri/src/commands/import_export.rs"
  - "src-tauri/src/commands/misc.rs"
  - "src-tauri/src/commands/tool_lifecycle_command.rs"
  - "src-tauri/src/commands/tool_version.rs"
  - "src-tauri/src/commands/tool_process.rs"
  - "src-tauri/src/commands/tool_discovery.rs"
  - "src-tauri/src/commands/tool_uninstall.rs"
  - "src-tauri/src/settings.rs"
  - "src-tauri/src/app_update.rs"
  - "src-tauri/tauri.windows.conf.json"
  - "src/hooks/useSettings.ts"
  - "src/lib/modelInfoDev.ts"
  - "src/components/mcp/McpDiscoveryImportDialog.tsx"
  - "src/components/sessions/reader/exportMarkdown.ts"
entry_symbols:
  - "codex_provider_uses_gemini_native"
  - "should_convert_codex_responses_to_gemini_native"
  - "CC_SWITCH_CODEX_MODEL_PROVIDER_ID"
  - "preserve_codex_unmanaged_mcp_servers"
  - "pricing_tier"
  - "scan_unmanaged_mcp_servers"
  - "import_mcp_from_apps"
  - "run_post_import_sync"
  - "resolve_update_command"
  - "prefetch_latest"
related_documents:
  - "../CATALOG.md"
  - "./vscode-cli-discovery-and-terminal-launch.md"
  - "./provider-preset-and-edit-sync.md"
  - "./preset-manifest-hot-update.md"
  - "./model-connectivity-probe.md"
  - "./skills-sync-and-resync-conflict.md"
  - "./usage-provider-attribution-and-dedup.md"
last_verified: "2026-12-23"
source_revision: "91b03cb81+uncommitted"
verified_by: "project-docs 增量同步（子代理）"
verification_scope: "2026-12-23 仅核对本次 schema.rs / proxy / services 用量归属改动未破坏本文既有同步边界（新增表与用量归属契约另见专篇）；原上游同步各项能力与审查边界沿用 2026-12-19 归档，未重跑或实机验证"
invalidated_by:
  - "src-tauri/src/proxy/**"
  - "src-tauri/src/services/**"
  - "src-tauri/src/commands/**"
  - "src-tauri/src/database/schema.rs"
  - "src-tauri/src/codex_config.rs"
  - "src-tauri/src/live/project/**"
  - "src-tauri/src/session_manager/**"
  - "src-tauri/src/settings.rs"
  - "src-tauri/src/app_update.rs"
  - "src-tauri/tauri.windows.conf.json"
  - "src/hooks/useSettings.ts"
  - "src/lib/modelInfoDev.ts"
  - "src/components/mcp/**"
  - "src/components/sessions/reader/**"
---

# 本地上游增量同步能力与验收边界

## 1. 状态与来源

本轮是按功能片段接入的本地适配，状态为 **draft：部分实现已落盘，完整验收未通过**，不能据此宣称完整合并上游提交或支持上游所有能力。

历史范围见 [收尾汇报](../../../TaskList/20261219-01-上游增量同步改造/03_收尾汇报.md)：其记录本地基线 f47e8a281 / 4.0.63、上游核对点 9c4ed616eda5ae72d5274e5ac3cde224c4b87f6e，共检查 300 个提交。本次只读取文件，未重新查询 Git 或远端；这些编号是归档基线，不是本次核验的当前 HEAD。后续同步应结合实际源码差异判断，不能仅按候选数量推算已合并数量。

## 2. 已存在的能力入口

以下为源码静态确认的实现，均不代表真实账号、外部服务或桌面端到端验收通过。

| 领域 | 本地实际能力与边界 | 主要源码与符号 |
|---|---|---|
| Codex 协议 | 显式配置识别 Gemini Native，上游协议不靠 base URL 猜测；仅匹配 Responses 端点时进入相应转换。流式覆盖具有请求改写与客户端响应形态恢复入口。 | proxy/providers/codex.rs：codex_provider_uses_gemini_native、should_convert_codex_responses_to_gemini_native；proxy/upstream_stream_mode.rs：rewrite_request、restore_client_shape（均在 src-tauri/src/ 下） |
| Codex 配置 | 内置供应商识别含 gcp；保留 custom 标识及非托管 MCP 保护。直连配置以 live 为底合并卡片键，保留卡片未写的注释、projects、mcp_servers 等用户内容。 | src-tauri/src/codex_config.rs；src-tauri/src/services/provider/codex_direct.rs：plan、Planned |
| Antigravity | 网关投影按协议处理模型与思考级别：openai 支持 low 至 max，genai 到 xhigh；授权服务存在登录状态恢复路径。 | src-tauri/src/live/project/agy.rs：EFFORT_LEVELS、GENAI_EFFORT_LEVELS、AgyProjection；src-tauri/src/services/agy_account/mod.rs |
| 用量与计价 | 请求思考强度、Fast / 长上下文计价标签已有存储与计算入口；计价适用性受应用与模型判断限制，不是所有模型统一加价。modelinfo.dev 数据解析与查询入口已存在。 | src-tauri/src/database/schema.rs；src-tauri/src/proxy/usage/codex_pricing.rs：supports_tiers、adjust_context、pricing_tier；src/lib/modelInfoDev.ts：fetchModelInfoDev |
| 会话 | Claude 分叉元数据后的项目恢复已有解析回归用例；阅读器 Markdown 导出支持章节，并接收当前视图 filter，默认全部，思考内容另由选项控制。 | src-tauri/src/session_manager/providers/claude.rs；src/components/sessions/reader/exportMarkdown.ts：MarkdownExportOptions、turnToMarkdown |
| MCP 与设置 | 本地未托管 MCP 扫描、勾选导入已连接命令与对话框；设置自动保存通过 Promise 队列串行处理。 | src-tauri/src/commands/mcp.rs：scan_unmanaged_mcp_servers、import_mcp_from_apps；src/components/mcp/McpDiscoveryImportDialog.tsx；src/hooks/useSettings.ts：autoSaveQueueRef |
| 导入恢复 | 导入和备份恢复后调用 run_post_import_sync，同步 live、重载设置及数据库全局代理；后置同步失败返回 warning，不等同于导入数据本身失败。 | src-tauri/src/commands/import_export.rs：run_post_import_sync、post_sync_warning_from_result、attach_warning |
| 工具与窗口 | Windows NVM 路径识别、Scoop shim 对应 app 的升级命令已存在；窗口最低高度为 560，标题仍为 CC Switch Mine。安装目标选择和多源版本回退仍不完整，见下节。 | src-tauri/src/commands/tool_discovery.rs；src-tauri/src/commands/tool_lifecycle_command.rs：scoop_app_from_shim_text、scoop_update_command；src-tauri/tauri.windows.conf.json |

数据库兼容方式是打开库时幂等补缺列：proxy_request_logs.reasoning_effort、pricing_tier 为可空列，session_log_sync.reasoning_effort_synced 默认 0；不能把该实现表述成已验证所有历史数据库的升级、降级兼容性。（2026-12-23 增量复核：`src-tauri/src/database/schema.rs` 另幂等新增 `provider_switch_history` 表与索引且未升级 `SCHEMA_VERSION`，同时 `proxy/**` 与 `services/**` 新增用量统计供应商归属、Antigravity OpenAI/Responses 代理记账与跨源去重、确定性历史回填，详见专篇 [usage-provider-attribution-and-dedup.md](./usage-provider-attribution-and-dedup.md)；本文所述其余同步边界与审查未过审项保持不变。）

## 3. 必须保留的本地契约

- **Codex custom 的精确边界**：CC_SWITCH_CODEX_MODEL_PROVIDER_ID 仍为 custom，未按上游改成新的第三方供应商 ID。但不能写成“任何模式都只写 custom”：codex_direct.rs 的既有代理路径在允许且盘上有官方登录等条件下可用内置 openai / openai_base_url；带特定客户端字段、暂停官方登录或统一历史等条件会影响选择。直连、代理和聚合须分别按 plan 的实际分支核对。聚合还保留自身子代理配置取舍，不能整套覆盖为上游表单行为。
- **用户自有配置**：Codex 保留 live 中卡片未声明的键和系统/非托管 MCP；Antigravity 网关投影保留无关顶层配置，其回归用例包含 plugins、userSettings。不能把同步理解为整文件替换。
- **本地产品与发布源**：配置目录仍为 .cc-switch-mine；app_update.rs 指向 dooooraemon/cc-switch-mine 发布源。本轮归档明确限定五应用范围，不恢复外围应用、云同步、预设包或上游分发配置。
- **既有能力继续按专篇维护**：[预设与编辑同步](./provider-preset-and-edit-sync.md)、[Flexem 清单热更新](./preset-manifest-hot-update.md)、[模型探测](./model-connectivity-probe.md)、[Skills 按应用同步与冲突处理](./skills-sync-and-resync-conflict.md) 保留各自契约。本轮不据汇报将这些专篇自动提升为 verified，也不宣称强制复制技能或自动增删官方卡已接入。
- **VS Code 托管保护**：默认安装来源为 vscode 时升级返回 Unmanaged；卸载按来源和路径双重保护。识别到插件 CLI 不代表可管理该插件的安装、升级或删除，详见 [CLI 专篇](./vscode-cli-discovery-and-terminal-launch.md)。

## 4. 未过审项目（全部保持 draft）

收尾汇报的 Standards 和 Spec 均为不通过。以下保留历史审查边界，并标记后续补齐项；其他项本次未重新验收，本文不修复源码或测试。

| 审查 | 未完成项与源码现状 | 后续验收边界 |
|---|---|---|
| Spec（后续局部补齐） | `20261219-02-CLI副本与模型预设改造` 已接通指定副本计划、锁内重核、npm/Scoop 归属校验和按选中路径复查版本；未扩展安装渠道。 | 详见 [CLI 专篇](./vscode-cli-discovery-and-terminal-launch.md)。隔离测试通过仅引用后续归档，真实升级和跨平台尚未实测，不据此宣称原任务整体验收通过。 |
| Spec | 多源版本查询未实现。tool_version.rs 的 prefetch_latest 对 npm 工具只取 registry dist-tags，agy 走自身清单；resolve_latest 消费该结果。Claude 的通道选择仍是同一份 dist-tags 内选择。 | 主源优先、延迟预取、备用源回退与超时尚待实现及测试。现有本地探测和单源请求并行，不等于多源回退；请求超时已有处理，不应写成完全没有超时保护。 |
| Standards | parse_session_recovers_project_after_fork_metadata 与 codex_fast_pricing_follows_each_request_and_survives_backfill 等磁盘用例仍使用 tempdir，未按项目要求使用 TestHome。 | 按规则隔离目录；涉及环境和全局状态的用例串行化。汇报未发现真实用户目录污染证据，不能反向宣称已发生污染。 |
| Standards | tool_process.rs 的 wsl2_runs_tool_through_login_shell 带无条件 ignore 属性；普通测试即使有 WSL 也不自动执行。 | 以真实能力检测限定跳过并输出原因，保留原断言。普通全测通过不等于该 WSL2 实机契约已验证。 |

## 5. 验证证据的使用限制

- 归档报告 Rust 全测三轮通过（每轮 4471 单测、8 忽略、157 集成测试），前端 3225 用例、类型检查与 Vite 构建通过。这些是任务记录中的既有证据，本次文档维护未重跑或独立复核运行结果。
- 归档同时保留全仓 Prettier 未通过、隔离环境 PATH 差异未彻底定位，以及真实账号、外部上游、系统钥匙串、实机安装升级、高 DPI 桌面交互未实测等限制；没有生成 MSI。
- 测试成功不消除上述四项审查结论。本说明保持 draft，不构成完整验收或发布就绪声明。后续行为变化须同步更新本文及 CATALOG.md。
