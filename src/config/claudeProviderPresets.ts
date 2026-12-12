/**
 * 预设供应商配置模板
 */
import type { ClaudeStackModel, ProviderCategory } from "../types";
import type { PresetFamilyFields } from "./presetFamilies";

export interface TemplateValueConfig {
  label: string;
  placeholder: string;
  defaultValue?: string;
  editorValue: string;
}

/**
 * 预设供应商的视觉主题配置
 */
export interface PresetTheme {
  /** 图标类型：'claude' | 'codex' | 'gemini' | 'generic' */
  icon?: "claude" | "codex" | "gemini" | "generic";
  /** 背景色（选中状态），支持 Tailwind 类名或 hex 颜色 */
  backgroundColor?: string;
  /** 文字色（选中状态），支持 Tailwind 类名或 hex 颜色 */
  textColor?: string;
}

export interface ProviderPreset extends PresetFamilyFields {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  // 新增：第三方/聚合等可单独配置获取 API Key 的链接
  apiKeyUrl?: string;
  settingsConfig: object;
  isOfficial?: boolean; // 标识是否为官方预设
  isPartner?: boolean; // 标识是否为商业合作伙伴
  primePartner?: boolean; // 旧版的置顶合作伙伴标记；v7 起界面不再读取，新预设不写
  partnerPromotionKey?: string; // 合作伙伴促销信息的 i18n key
  category?: ProviderCategory; // 新增：分类
  // 新增：指定该预设所使用的 API Key 字段名（默认 ANTHROPIC_AUTH_TOKEN）
  apiKeyField?: "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY";
  // 新增：模板变量定义，用于动态替换配置中的值
  templateValues?: Record<string, TemplateValueConfig>; // editorValue 存储编辑器中的实时输入值
  // 新增：请求地址候选列表（用于地址管理/测速）
  endpointCandidates?: string[];
  // 新增：视觉主题配置
  theme?: PresetTheme;
  // 图标配置
  icon?: string; // 图标名称
  iconColor?: string; // 图标颜色

  // Claude API 格式（仅 Claude 供应商使用）
  // - "anthropic" (默认): Anthropic Messages API 格式，直接透传
  // - "openai_chat": OpenAI Chat Completions 格式，需要格式转换
  // - "openai_responses": OpenAI Responses API 格式，需要格式转换
  // - "gemini_native": Gemini Native generateContent API 格式，需要格式转换
  apiFormat?:
    | "anthropic"
    | "openai_chat"
    | "openai_responses"
    | "gemini_native";

  // 供应商类型标识（用于特殊供应商检测）
  // - "github_copilot": GitHub Copilot 供应商（需要 OAuth 认证）
  // - "codex_oauth": OpenAI Codex via ChatGPT Plus/Pro 反代（需要 OAuth 认证）
  providerType?: "github_copilot" | "codex_oauth";

  // 是否需要 OAuth 认证（而非 API Key）
  requiresOAuth?: boolean;

  // 是否在 UI 中隐藏该预设（预设仍存在，仅不在列表中显示）
  hidden?: boolean;

  // 获取模型列表使用的完整 URL（覆写自动候选逻辑）
  // 缺省时后端基于 baseURL 自动尝试 /v1/models、/models 以及剥离已知兼容子路径后的变体。
  modelsUrl?: string;

  // 预设自带的 Claude Code 多模型列表：选中预设时写入 `meta.stackModels`，并同步生成
  // `settingsConfig.modelPicker` / `modelSettings` / `env.ANTHROPIC_MODEL`。缺省时保持
  // 现状（列表跟着模型映射走）。
  stackModels?: ClaudeStackModel[];
  // 预设的请求地址是否已是完整端点（true 时保存进 `meta.isFullUrl`，不再拼接路径）。
  isFullUrl?: boolean;
  // 卡片子代理请求思考强度，选中预设时写入 `meta.claudeSubagentReasoningEffort`。
  claudeSubagentReasoningEffort?: string;
}

// Flexem 的 Claude Code 模型清单分两类：
// - 直连通道（`/v1/code/completion`，原生 Anthropic Messages）实测除 Claude 外还能调用
//   Gemini 与 DeepSeek，这些模型全部放进直连卡；
// - 路由通道（`/v1/codex/responses`）只保留直连卡拿不到的 GPT 模型，避免和直连卡重复。
// Codex / Claude Desktop 预设各自维护对应应用的清单，不经由这两个函数。
// 函数返回新数组和新对象，每条预设各拿一份，互不共享。
const flexemDirectModels = (): ClaudeStackModel[] => [
  {
    model: "claude-opus-5-5",
    displayName: "claude-opus-5-5",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "claude-fable-5-2",
    displayName: "claude-fable-5-2",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "claude-sonnet-5-5",
    displayName: "claude-sonnet-5-5",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "gemini-4-hydrogen",
    displayName: "gemini-4-hydrogen",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "gemini-4-neon",
    displayName: "gemini-4-neon",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "gemini-4-carbon",
    displayName: "gemini-4-carbon",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "gemini-4-argon",
    displayName: "gemini-4-argon",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "gemini-3.8-flash",
    displayName: "gemini-3.8-flash",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "deepseek-flash",
    displayName: "deepseek-flash",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "deepseek-v4-pro",
    displayName: "deepseek-v4-pro",
    oneM: true,
    autoCompactWindow: 850000,
  },
];

const flexemGptModels = (): ClaudeStackModel[] => [
  {
    model: "gpt-6.2-astra",
    displayName: "gpt-6.2-astra",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "gpt-6.2-sol",
    displayName: "gpt-6.2-sol",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "gpt-6-luna",
    displayName: "gpt-6-luna",
    oneM: true,
    autoCompactWindow: 850000,
  },
  {
    model: "gpt-6.3-astra",
    displayName: "gpt-6.3-astra",
    oneM: true,
    autoCompactWindow: 850000,
  },
];

export const providerPresets: ProviderPreset[] = [
  {
    name: "Claude Official",
    websiteUrl: "https://www.anthropic.com/claude-code",
    settingsConfig: {
      env: {},
    },
    isOfficial: true, // 明确标识为官方预设
    category: "official",
    theme: {
      icon: "claude",
      backgroundColor: "#D97757",
      textColor: "#FFFFFF",
    },
    icon: "anthropic",
    iconColor: "#D4915D",
  },
  {
    name: "GitHub Copilot",
    websiteUrl: "https://github.com/features/copilot",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.githubcopilot.com",
        ANTHROPIC_MODEL: "claude-sonnet-5",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-haiku-4.5",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-sonnet-5",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-sonnet-5",
      },
    },
    category: "third_party",
    apiFormat: "openai_chat",
    providerType: "github_copilot",
    requiresOAuth: true,
    icon: "github",
    iconColor: "#000000",
  },
  {
    name: "Codex",
    websiteUrl: "https://openai.com/chatgpt/pricing",
    settingsConfig: {
      env: {
        // base_url 由代理后端强制重写为 chatgpt.com/backend-api/codex
        // 用户无需配置
        ANTHROPIC_BASE_URL: "https://chatgpt.com/backend-api/codex",
        ANTHROPIC_MODEL: "gpt-5.6-sol",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "gpt-5.6-luna",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "gpt-5.6-sol",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "gpt-5.6-sol",
        // Claude Code falls back to a 200K context window for unrecognized
        // non-Claude model ids. The ChatGPT Codex backend catalogs gpt-5.6-sol
        // at a 272K window (Codex budgets 95% of it), not the 1.05M API window;
        // it was 372K until mid-2026 (openai/codex#31860). Same cap as every
        // GPT window CC Switch fills (GPT_CONTEXT_WINDOW_CAP). Pin both knobs:
        // the compact window equals min(model window, value), and the routing
        // alias gets a 1M model window, so the compact window is what keeps the
        // trigger under the backend's limit.
        // Tweak these directly in the JSON editor; no form fields on purpose.
        CLAUDE_CODE_MAX_CONTEXT_TOKENS: "272000",
        CLAUDE_CODE_AUTO_COMPACT_WINDOW: "272000",
      },
    },
    category: "third_party",
    apiFormat: "openai_responses",
    providerType: "codex_oauth",
    requiresOAuth: true,
    icon: "openai",
    iconColor: "#000000",
  },
  {
    // Flexem 公司账号 - 直连通道：`/v1/code/completion` 是原生 Anthropic Messages 端点，
    // 实测 Claude、Gemini、DeepSeek 均可用，模型清单由本预设携带并在选中时同步进
    // modelPicker / modelSettings；Key 留空由同事自填。
    name: "Flexem-Claude/Gemini/DS",
    websiteUrl: "https://chat.fbox360.com/",
    apiKeyUrl: "https://chat.fbox360.com/",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://ag.fbox360.com/v1/code/completion",
        ANTHROPIC_AUTH_TOKEN: "",
        CLAUDE_CODE_AUTO_MODE_SERVER: "0",
        ANTHROPIC_MODEL: "claude-opus-5-5[1m]",
        CLAUDE_CODE_AUTO_COMPACT_WINDOW: "1000000",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-opus-5-5[1m]",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-opus-5-5[1m]",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-opus-5-5[1m]",
      },
    },
    category: "third_party",
    theme: { icon: "generic" },
    stackModels: flexemDirectModels(),
  },
  {
    // Flexem 公司账号 - GPT 路由通道：GPT 三个模型在 `/v1/code/completion` 上无权访问，
    // 只能走 openai_responses 格式转换且地址是完整端点（isFullUrl）；子代理默认
    // deepseek-flash[1m] 并强制生效，思考强度 max。
    name: "Flexem-GPT",
    websiteUrl: "https://chat.fbox360.com/",
    apiKeyUrl: "https://chat.fbox360.com/",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://ag.fbox360.com/v1/codex/responses",
        ANTHROPIC_AUTH_TOKEN: "",
        CLAUDE_CODE_AUTO_MODE_SERVER: "0",
        ANTHROPIC_MODEL: "gpt-6.2-astra[1m]",
        CLAUDE_CODE_AUTO_COMPACT_WINDOW: "1000000",
        CLAUDE_CODE_SUBAGENT_MODEL: "deepseek-flash[1m]",
        CLAUDE_CODE_SUBAGENT_MODEL_FORCE: "1",
      },
    },
    category: "third_party",
    apiFormat: "openai_responses",
    theme: { icon: "generic" },
    stackModels: flexemGptModels(),
    isFullUrl: true,
    claudeSubagentReasoningEffort: "max",
  },
];
