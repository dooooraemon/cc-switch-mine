# 技术设计方案 01：Opus 5.6 全功能支持

## 1. 方案基线与需求引用

- 日期：2026-12-22
- 仓库基线：`main`（当前最新提交 `e62046ed8`）
- 需求引用：[01_详细需求.md](../01_详细需求.md)（需求 1）
- 与方案 02 关系：改动文件集合完全正交，无前置依赖，可并行实施。

## 2. 已确认的决定

| 事项 | 边界与结论 |
|---|---|
| 预设清单策略 | `presets/manifest.json` 中直接用 `claude-opus-5-6` 替换各 Flexem 预设中的 `claude-opus-5-5` |
| 通用能力兼容策略 | 定价、探测、Copilot 官方列表、小版本目录映射与 Thinking 优化器均新增 `claude-opus-5-6`，并保留 `claude-opus-5-5` 历史兼容 |
| 模型规格与定价 | 上下文 1M、最大输出 128K、自适应思考（不可禁用、接受无签名工具历史）；定价与 Opus 5.5 相同：输入 `4`、输出 `20`、缓存读 `0.20`、缓存写 `5`（美元 / 百万 token） |
| 既有用户数据 | 不自动迁移用户数据库中已保存的旧卡片与历史日志 |

## 3. 背景、目标与非目标

- **背景**：当前工程预设清单 `presets/manifest.json`（`2026.12.19.1`）以及后端多个模型表仅覆盖到 `claude-opus-5-5`。用户要求各功能支持最新的 Opus 5.6 模型，并在 Flexem 预设中直接替换 `claude-opus-5-5`。
- **目标**：完整覆盖热更新预设清单、常用探测候选、Copilot 官方候选、Claude Code / Desktop 小版本目录映射、Thinking 优化器规则与默认模型定价表，并更新相关单测与回归测试。
- **非目标**：不修改 `src/config/claudeProviderPresets.ts` 等内置基线（内置仅保留官方/OAuth 预设）；不自动替换历史测试夹具中仅用于测试通用回放/解析能力的 `claude-opus-5-5`；不改动 `src-tauri/src/services/session_usage_agy/native_models.rs` 等历史样本。

## 4. 现状与关键约束（基于源码证据）

- `presets/manifest.json`（`manifestVersion: "2026.12.19.1"`）：
  - `claude.upsert[0]`（`Flexem-Claude/Gemini/DS`）：`env.ANTHROPIC_DEFAULT_{HAIKU,SONNET,OPUS}_MODEL` 均为 `"claude-opus-5-5[1m]"`，`stackModels[0]` 为 `claude-opus-5-5`（`oneM: true`、`autoCompactWindow: 850000`）。
  - `codex.upsert[0]`（`Flexem-Claude`）：`config` 内 `model = "claude-opus-5-5"`，`modelCatalog[0]` 为 `claude-opus-5-5`。
  - `claudeDesktop.upsert[0]`（`Flexem-Claude`）与 `claudeDesktop.upsert[1]`（`Flexem-Claude/Gemini/DS`）：首条 `modelRoutes` 的 `routeId` 与 `upstreamModel` 均为 `"claude-opus-5-5"`。
- `src/config/commonProbeModels.ts`：`BUILTIN_VENDOR_MODELS.claude` 当前未包含 `claude-opus-5-6`（也未包含 `5-5`）。
- `src/config/copilotProviderPresets.ts`：`copilotOfficialPreset.models` 当前含 `"claude-opus-5.5"`。
- `src-tauri/src/live/project/claude.rs`：`POINT_RELEASE_CLIENT_IDS` 仅含 `(PROXY_OPUS_ALIAS, "opus-5", "5", "claude-opus-5-5")`；`claude_desktop_config.rs::published_route_id`、`model_mapper.rs` 均复用 `point_release_client_id`。
- `src-tauri/src/proxy/thinking_optimizer.rs`：
  - `uses_adaptive_thinking` 与 `adaptive_thinking_is_default` 已通过 `"opus-5"` 子串匹配 `opus-5-6`。
  - `thinking_cannot_be_disabled` 与 `accepts_unsigned_tool_history` 当前显式列出 `"opus-5-5"`，缺少 `"opus-5-6"`。
- `src-tauri/src/database/schema.rs`：`model_pricing` 默认种子表含 `("claude-opus-5-5", "Claude Opus 5.5", "4", "20", "0.20", "5")`，老库启动时会按 `INSERT OR IGNORE` 补齐新增种子行。

## 5. 设计决策与冲突说明

1. **预设清单替换**：`presets/manifest.json` 递增 `manifestVersion` 为 `"2026.12.22.1"`，更新 `updatedAt` 为 `"2026-12-22T00:00:00Z"` 与 `notes`，将 4 条 Flexem 预设中的 `claude-opus-5-5` 直接替换为 `claude-opus-5-6`（保持 `[1m]`、顺序、窗口、模态、思考档位及 `supports1m: true` 不变，保持 `env` 不新增 `ANTHROPIC_MODEL`）。
2. **通用能力新增并兼容 5.5**：
   - `commonProbeModels.ts`：`BUILTIN_VENDOR_MODELS.claude` 首位追加 `"claude-opus-5-6"`（离线无清单也可探测，合并时自动去重）。
   - `copilotProviderPresets.ts`：`copilotOfficialPreset.models` 在 `"claude-opus-5.5"` 前追加 `"claude-opus-5.6"`。
   - `live/project/claude.rs`：`POINT_RELEASE_CLIENT_IDS` 在 `"5"` 之前插入 `(PROXY_OPUS_ALIAS, "opus-5", "6", "claude-opus-5-6")`。由于匹配规则检查小数/横杠后非数字且非点号，不会与 `opus-5-5` 或 `opus-5-60` 冲突。
   - `thinking_optimizer.rs`：`thinking_cannot_be_disabled` 与 `accepts_unsigned_tool_history` 均补充 `"opus-5-6"`，保留 `"opus-5-5"`。
   - `database/schema.rs`：`model_pricing` 种子数据在 `claude-opus-5-5` 之前插入 `("claude-opus-5-6", "Claude Opus 5.6", "4", "20", "0.20", "5")`。
3. **冲突说明**：
   > 冲突说明：与既有文档 `docs/knowledge/features/provider-preset-and-edit-sync.md` 存在冲突（原约定为 Flexem 预设 `manifestVersion` 为 `2026.12.19.1` 且首行/三档为 `claude-opus-5-5`），本次调整原因是用户明确要求各功能新增 `claude-opus-5-6` 并在 Flexem 预设中直接替换 `claude-opus-5-5`。收尾阶段将通过 `project-docs`（模式 B）同步更新该文档。

## 6. 预计改动文件与符号清单

| 文件路径 | 改动职责与符号 | 不可破坏的既有行为 |
|---|---|---|
| `presets/manifest.json` | 更新版本为 `2026.12.22.1`，将 Flexem 预设中的 `claude-opus-5-5` 替换为 `claude-opus-5-6` | 其余模型顺序、凭据字段、不写 `ANTHROPIC_MODEL`、其他 Flexem 预设保持不变 |
| `src/config/commonProbeModels.ts` | `BUILTIN_VENDOR_MODELS.claude` 首位新增 `"claude-opus-5-6"` | 既有分组顺序与去重规则不变 |
| `src/config/copilotProviderPresets.ts` | `copilotOfficialPreset.models` 新增 `"claude-opus-5.6"` | 保留 `"claude-opus-5.5"` 与其他官方候选 |
| `src-tauri/src/live/project/claude.rs` | `POINT_RELEASE_CLIENT_IDS` 新增 `opus-5-6` 条目；补充单测 | `opus-5-5` / `sonnet-5-5` / `fable-5-2` / `fable-5-1` 映射不变 |
| `src-tauri/src/claude_desktop_config.rs` | 补充 `claude-opus-5-6` / `claude-opus-5.6` 路由发布与请求映射回归单测 | `claude-opus-5-5` 与用户显式自定义键优先逻辑不变 |
| `src-tauri/src/proxy/thinking_optimizer.rs` | `thinking_cannot_be_disabled`、`accepts_unsigned_tool_history` 新增 `"opus-5-6"`；补充单测 | `opus-5-5`、`sonnet-5-5`、`fable-5-2` 及旧模型逻辑不变 |
| `src-tauri/src/database/schema.rs` | `model_pricing` 种子数据新增 `claude-opus-5-6` | 保留 `claude-opus-5-5` 与用户自定义覆盖价 |
| `src-tauri/src/database/tests.rs` | 补充 `claude-opus-5-6` 种子定价断言 | 原 `claude-opus-5-5` 定价断言不变 |
| `tests/config/flexemPresets.test.ts` | 同步 Flexem 预设中 `claude-opus-5-5` → `claude-opus-5-6` 断言 | 保留其余模型顺序、无 `gpt-6.2-astra` 等断言 |
| `tests/components/ProviderForm.flexemPresets.test.tsx` | 同步 Flexem Claude Code 预设首行模型为 `claude-opus-5-6[1m]` | 保留不写 `ANTHROPIC_MODEL` 等断言 |
| `tests/components/ClaudeDesktopProviderForm.test.tsx` | 同步 Flexem Claude Desktop 预设路由断言为 `claude-opus-5-6` | 保留其余路由行数与自定义路由断言 |
| `tests/config/presetManifest.test.ts` | 若存在版本号或模型快照断言则同步更新 | 保留全部清单校验规则 |
| `tests/lib/presetRegistry.test.ts` | 在既有 `commonProbeModels` 测试块中补充无清单时仍含 `claude-opus-5-6` 且与清单合并去重的断言 | 不破坏既有厂商分组与版本 mock 断言 |

## 7. 兼容性与风险

- **兼容性**：老库启动时 `model_pricing` 通过 `INSERT OR IGNORE` 补齐 `claude-opus-5-6` 且不覆盖已有价格；`claude-opus-5-5` 全链路保留兼容。
- **风险与回滚**：热更新清单具备版本仲裁，本地提交前远端不会下发；若需回滚只需恢复原条目并以更高版本号发布。

## 8. 验证方案

- **步骤 4 构建与测试命令**：
  - `cargo test --manifest-path src-tauri/Cargo.toml live::project::claude`
  - `cargo test --manifest-path src-tauri/Cargo.toml claude_desktop_config`
  - `cargo test --manifest-path src-tauri/Cargo.toml thinking_optimizer`
  - `cargo test --manifest-path src-tauri/Cargo.toml database::tests`
  - `cargo test --manifest-path src-tauri/Cargo.toml repository_manifest_passes_validation`
  - 对应前端 Vitest 用例（`flexemPresets`、`presetManifest`、`ProviderForm.flexemPresets`、`ClaudeDesktopProviderForm`、探针候选测试）
  - 主代理汇总后统一跑 `pnpm.cmd typecheck`、`pnpm.cmd test:unit`、`cargo test --manifest-path src-tauri/Cargo.toml`。
- **步骤 5 执行效果验证**：
  - 注入仓库最新 `presets/manifest.json` 核对 Flexem 4 条受影响预设均已为 `claude-opus-5-6` 且 `env` 不含 `ANTHROPIC_MODEL`。
  - 验证离线（无清单）探针候选含 `claude-opus-5-6`、有清单去重无重复。
  - 验证内存数据库初始化包含 `claude-opus-5-6`（`$4/$20/$0.20/$5`）与 `claude-opus-5-5`；验证 `point_release_client_id` 与 `thinking_optimizer` 对 `claude-opus-5-6` / `claude-opus-5.6` / `[1m]` / 日期变体的处理结果。
  - 注：不外发真实凭据调用线上 API；实测线上 `https://ag.fbox360.com/v1/code/completion/v1/messages` 探测 `claude-opus-5-6` 已在需求分析阶段确认 HTTP 200（但上游网关当前实际回显模型名为 `claude-sonnet-5-5`，属上游映射策略，将在收尾汇报中注明为残余提示）。

## 9. 实施清单

- [x] 更新 `presets/manifest.json`（版本号递增为 `2026.12.22.1`，替换 Flexem 预设中的 `claude-opus-5-5` 为 `claude-opus-5-6`）。
- [x] 更新 `src/config/commonProbeModels.ts` 与 `src/config/copilotProviderPresets.ts`。
- [x] 更新 `src-tauri/src/live/project/claude.rs`、`src-tauri/src/proxy/thinking_optimizer.rs`、`src-tauri/src/database/schema.rs`。
- [x] 同步更新并补充前后端单测与回归用例（含 `tests/config/presetManifest.test.ts` 核验与 `tests/lib/presetRegistry.test.ts` 探针候选断言）。
- [x] 运行本子任务相关单测及 `git diff --check` 并汇报结果。
