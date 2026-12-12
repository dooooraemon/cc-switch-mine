/**
 * Codex 预设供应商配置模板
 */
import { ProviderCategory } from "../types";
import type {
  CodexApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
} from "../types";
import type { PresetTheme } from "./claudeProviderPresets";
import type { PresetFamilyFields } from "./presetFamilies";

export interface CodexProviderPreset extends PresetFamilyFields {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  // 第三方供应商可提供单独的获取 API Key 链接
  apiKeyUrl?: string;
  auth: Record<string, any>; // 将写入 ~/.codex/auth.json
  config: string; // 将写入 ~/.codex/config.toml（TOML 字符串）
  isOfficial?: boolean; // 标识是否为官方预设
  isPartner?: boolean; // 标识是否为商业合作伙伴
  primePartner?: boolean; // 旧版的置顶合作伙伴标记；v7 起界面不再读取，新预设不写
  partnerPromotionKey?: string; // 合作伙伴促销信息的 i18n key
  category?: ProviderCategory; // 新增：分类
  isCustomTemplate?: boolean; // 标识是否为自定义模板
  // 新增：请求地址候选列表（用于地址管理/测速）
  endpointCandidates?: string[];
  // 新增：视觉主题配置
  theme?: PresetTheme;
  // 图标配置
  icon?: string; // 图标名称
  iconColor?: string; // 图标颜色
  // Codex API 格式
  apiFormat?: CodexApiFormat;
  // 仅用于区分托管认证来源；各 OAuth provider 的认证流程彼此独立。
  providerType?: "codex_oauth" | "github_copilot";
  // OAuth 预设：隐藏 API Key 输入，保存前要求已登录托管账号
  requiresOAuth?: boolean;
  // Codex Chat 本地路由模式下的模型目录
  modelCatalog?: CodexCatalogModel[];
  // Codex Responses -> Chat Completions reasoning capability defaults
  codexChatReasoning?: CodexChatReasoning;
  // Session-based prompt-cache routing override for Chat Completions upstreams
  promptCacheRouting?: PromptCacheRoutingMode;
  // 是否在 UI 中隐藏该预设（预设仍存在，仅不在列表中显示）
  hidden?: boolean;
}

/**
 * 生成第三方供应商的 config.toml
 */
export function generateThirdPartyConfig(
  providerName: string,
  baseUrl: string,
  modelName = "gpt-5.6-sol",
  options?: {
    // 托管 OAuth 预设（requiresOAuth 卡）必须传 false：这类卡无静态 key，
    // requires_openai_auth = true 会被后端 keyless 安全闸拒绝切换
    // （provider.codex.config.official_auth_fallback）。
    requiresOpenAiAuth?: boolean;
    reasoningEffort?: string;
  },
): string {
  const tomlString = (value: string) => JSON.stringify(value);
  const requiresOpenAiAuth = options?.requiresOpenAiAuth ?? true;

  return `model_provider = "custom"
model = ${tomlString(modelName)}
model_reasoning_effort = ${tomlString(options?.reasoningEffort ?? "high")}

[model_providers.custom]
name = ${tomlString(providerName)}
base_url = ${tomlString(baseUrl)}
wire_api = "responses"
requires_openai_auth = ${requiresOpenAiAuth}`;
}

function modelCatalog(
  models: Array<
    | string
    | {
        model: string;
        displayName?: string;
        contextWindow?: number;
        // Native Responses (direct) overrides for the generated
        // model-catalogs.json. Omitted input modalities are inferred by the
        // backend: confirmed text-only models stay text-only; everything else
        // defaults to text+image.
        supportsParallelToolCalls?: boolean;
        inputModalities?: string[];
        // Vendor's OFFICIAL base_instructions; omit to inherit the neutral
        // template default. Required by Codex, so the backend always emits one.
        baseInstructions?: string;
        // Reasoning efforts the vendor's endpoint actually accepts (subset of
        // none/minimal/low/medium/high/xhigh/max/ultra). Omit to keep the
        // template's conservative none/high default. Pre-filled from official
        // vendor docs; users can still edit per provider in the form.
        reasoningLevels?: string[];
        defaultReasoningLevel?: string;
      }
  >,
): CodexCatalogModel[] {
  return models.map((entry) =>
    typeof entry === "string"
      ? { model: entry }
      : {
          model: entry.model,
          displayName: entry.displayName,
          contextWindow: entry.contextWindow,
          supportsParallelToolCalls: entry.supportsParallelToolCalls,
          inputModalities: entry.inputModalities,
          baseInstructions: entry.baseInstructions,
          reasoningLevels: entry.reasoningLevels,
          defaultReasoningLevel: entry.defaultReasoningLevel,
        },
  );
}

export const codexProviderPresets: CodexProviderPreset[] = [
  {
    name: "OpenAI Official",
    websiteUrl: "https://chatgpt.com/codex",
    isOfficial: true,
    category: "official",
    providerType: "codex_oauth",
    auth: {},
    config: ``,
    theme: {
      icon: "codex",
      backgroundColor: "#1F2937", // gray-800
      textColor: "#FFFFFF",
    },
    icon: "openai",
    iconColor: "#00A67E",
  },
  {
    name: "GitHub Copilot",
    websiteUrl: "https://github.com/features/copilot",
    auth: {},
    // Codex talks Responses to the local proxy. The proxy selects Copilot's
    // native Responses or Chat Completions transport from model capabilities.
    config: generateThirdPartyConfig(
      "github-copilot",
      "https://api.githubcopilot.com",
      "gpt-6-astra",
      { requiresOpenAiAuth: false },
    ),
    endpointCandidates: ["https://api.githubcopilot.com"],
    providerType: "github_copilot",
    requiresOAuth: true,
    // Image modalities come from live Copilot capabilities; otherwise infer them.
    modelCatalog: modelCatalog([
      {
        model: "gpt-6-astra",
        displayName: "GPT-6 Astra",
        contextWindow: 272000,
        reasoningLevels: ["low", "medium", "high", "xhigh", "max"],
        supportsParallelToolCalls: true,
      },
      {
        model: "gpt-5.6-sol",
        displayName: "GPT-5.6 Sol",
        contextWindow: 272000,
        reasoningLevels: ["none", "low", "medium", "high", "xhigh", "max"],
        supportsParallelToolCalls: true,
      },
      {
        model: "gpt-5.6-terra",
        displayName: "GPT-5.6 Terra",
        contextWindow: 272000,
        reasoningLevels: ["none", "low", "medium", "high", "xhigh", "max"],
        supportsParallelToolCalls: true,
      },
      {
        model: "gpt-5.6-luna",
        displayName: "GPT-5.6 Luna",
        contextWindow: 200000,
        reasoningLevels: ["none", "low", "medium", "high", "xhigh", "max"],
        supportsParallelToolCalls: true,
      },
      {
        model: "gpt-5.5",
        displayName: "GPT-5.5",
        contextWindow: 272000,
        reasoningLevels: ["none", "low", "medium", "high", "xhigh"],
        supportsParallelToolCalls: true,
      },
    ]),
    category: "third_party",
    icon: "github",
    iconColor: "#000000",
  },
  {
    // Flexem 公司账号 - Claude 通道：原生 Responses 请求由本地代理转成 Anthropic
    // Messages（apiFormat = "anthropic"）；窗口沿用参考卡（1M / 900K）。
    name: "Flexem-Claude",
    websiteUrl: "https://chat.fbox360.com/",
    apiKeyUrl: "https://chat.fbox360.com/",
    auth: { OPENAI_API_KEY: "" },
    config: `model_provider = "custom"
model = "claude-opus-5-5"
model_reasoning_effort = "high"
model_context_window = 1000000
model_auto_compact_token_limit = 900000

[model_providers.custom]
name = "Flexem-Claude"
base_url = "https://ag.fbox360.com/v1/code/completion"
wire_api = "responses"
requires_openai_auth = true`,
    category: "third_party",
    apiFormat: "anthropic",
    theme: { icon: "generic" },
    modelCatalog: modelCatalog([
      {
        model: "claude-opus-5-5",
        displayName: "claude-opus-5-5",
        contextWindow: 1000000,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high", "xhigh", "max", "ultra"],
        defaultReasoningLevel: "high",
      },
      {
        model: "claude-fable-5-2",
        displayName: "claude-fable-5-2",
        contextWindow: 1000000,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high", "xhigh", "max", "ultra"],
        defaultReasoningLevel: "high",
      },
      {
        model: "claude-sonnet-5-5",
        displayName: "claude-sonnet-5-5",
        contextWindow: 1000000,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high", "xhigh", "max", "ultra"],
        defaultReasoningLevel: "high",
      },
    ]),
  },
  {
    // Flexem 公司账号 - GPT/Gemini/DS 通道：直连 Responses，默认 gpt-6-astra、effort
    // ultra。参考卡里的「繁易AI」用量脚本与面板 Token 不随预设分发。
    name: "Flexem-GPT/Gemini/DS(codex)",
    websiteUrl: "https://chat.fbox360.com/",
    apiKeyUrl: "https://chat.fbox360.com/",
    auth: { OPENAI_API_KEY: "" },
    config: `model_provider = "custom"
model = "gpt-6-astra"
model_reasoning_effort = "ultra"
model_context_window = 1000000
model_auto_compact_token_limit = 900000

[model_providers.custom]
name = "Flexem-GPT/Gemini/DS"
base_url = "https://ag.fbox360.com/v1/codex"
wire_api = "responses"
requires_openai_auth = true`,
    category: "third_party",
    apiFormat: "openai_responses",
    theme: { icon: "generic" },
    // 模型目录逐项照抄公司参考卡（含各档思考档位与默认档）：GPT 目录窗口为 1.05M，
    // 与参考卡一致；tests/config/presetModelMetadata.test.ts 对 ag.fbox360.com 单独放行。
    modelCatalog: modelCatalog([
      {
        model: "gpt-6.2-astra",
        displayName: "gpt-6.2-astra",
        contextWindow: 1050000,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high", "xhigh", "max", "ultra"],
        defaultReasoningLevel: "max",
      },
      {
        model: "gpt-6.2-sol",
        displayName: "gpt-6.2-sol",
        contextWindow: 1050000,
        reasoningLevels: ["low", "medium", "high", "xhigh", "max", "ultra"],
        defaultReasoningLevel: "max",
      },
      {
        model: "gpt-6-luna",
        displayName: "gpt-6-luna",
        contextWindow: 1050000,
        reasoningLevels: ["low", "medium", "high", "xhigh", "max", "ultra"],
        defaultReasoningLevel: "max",
      },
      {
        model: "gemini-4-hydrogen",
        displayName: "gemini-4-hydrogen",
        contextWindow: 1048576,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high", "xhigh"],
      },
      {
        model: "gemini-4-neon",
        displayName: "gemini-4-neon",
        contextWindow: 1048576,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high", "xhigh"],
      },
      {
        model: "gemini-4-carbon",
        displayName: "gemini-4-carbon",
        contextWindow: 1048576,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high"],
      },
      {
        model: "gemini-4-argon",
        displayName: "gemini-4-argon",
        contextWindow: 1048576,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high"],
      },
      {
        model: "gemini-3.8-flash",
        displayName: "gemini-3.8-flash",
        contextWindow: 1048576,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high"],
      },
      {
        model: "deepseek-flash",
        displayName: "deepseek-flash",
        contextWindow: 1000000,
        inputModalities: ["text", "image"],
        reasoningLevels: ["none", "low", "high", "max"],
        defaultReasoningLevel: "max",
      },
      {
        model: "deepseek-v4-pro",
        displayName: "deepseek-v4-pro",
        contextWindow: 1000000,
        inputModalities: ["text", "image"],
        reasoningLevels: ["none", "low", "high", "max"],
      },
      {
        model: "gpt-6.3-astra",
        displayName: "gpt-6.3-astra",
        contextWindow: 1050000,
        inputModalities: ["text", "image"],
        reasoningLevels: ["low", "medium", "high", "xhigh", "max", "ultra"],
        defaultReasoningLevel: "max",
      },
    ]),
  },
];
