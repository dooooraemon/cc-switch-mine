/**
 * Claude Desktop 预设供应商配置模板
 *
 * 形态与 Claude Code 预设不同：
 * - baseUrl 是顶级字段，而不是 settingsConfig.env.ANTHROPIC_BASE_URL
 * - 模型信息以"Desktop 可见模型 ID → 上游模型"表达，
 *   对应后端 ClaudeDesktopModelRoute 的 routeId / model
 *
 * 翻译来源：src/config/claudeProviderPresets.ts
 */
import { ProviderCategory } from "../types";
import type { PresetTheme } from "./claudeProviderPresets";
import type { PresetFamilyFields } from "./presetFamilies";

export type ClaudeDesktopApiFormat =
  | "anthropic"
  | "openai_chat"
  | "openai_responses"
  | "gemini_native";

export interface ClaudeDesktopRoutePreset {
  routeId: string;
  upstreamModel: string;
  labelOverride?: string;
  supports1m: boolean;
}

/**
 * Claude Desktop 3P fail-all 校验接受的角色名。Desktop 1.12603.1+ 起白名单
 * 纳入 fable（app.asar 内 ["sonnet","opus","haiku","fable","mythos"]，实测
 * 2026-06-13）；此前 1.6259.1 仅接受 sonnet/opus/haiku。mythos 官方未公开
 * 发布，暂不暴露给用户。所有预设工厂、表单角色下拉、后端
 * `next_catalog_safe_route_id` 都从此映射派生 routeId，避免散落硬编码。
 */
export const CLAUDE_DESKTOP_ROLE_ROUTE_IDS = {
  sonnet: "claude-sonnet-5",
  opus: "claude-opus-5",
  fable: "claude-fable-5",
  haiku: "claude-haiku-4-5",
} as const;

export type ClaudeDesktopRoleId = keyof typeof CLAUDE_DESKTOP_ROLE_ROUTE_IDS;

export interface ClaudeDesktopProviderPreset extends PresetFamilyFields {
  name: string;
  nameKey?: string;
  websiteUrl: string;
  apiKeyUrl?: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  primePartner?: boolean; // 旧版的置顶合作伙伴标记；v7 起界面不再读取，新预设不写
  partnerPromotionKey?: string;

  baseUrl: string;
  apiKeyField?: "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY";

  mode: "direct" | "proxy";
  apiFormat?: ClaudeDesktopApiFormat;
  modelRoutes?: ClaudeDesktopRoutePreset[];
  providerType?: "github_copilot" | "codex_oauth";
  requiresOAuth?: boolean;
  // 是否在 UI 中隐藏该预设（预设仍存在，仅不在列表中显示）
  hidden?: boolean;

  endpointCandidates?: string[];
  theme?: PresetTheme;
  icon?: string;
  iconColor?: string;

  // 预设的请求地址是否已是完整端点（仅本地路由模式有意义），选中后写入 `meta.isFullUrl`。
  isFullUrl?: boolean;
}

/**
 * 非 Claude 上游模型用此工厂：route ID 使用 Claude Desktop 能通过校验的
 * Sonnet/Opus/Haiku 路由，真实品牌名只写入 labelOverride 和 upstreamModel。
 */
const brandedRoutes = (
  sonnet: string,
  opus: string,
  haiku: string,
  supports1m = false,
): ClaudeDesktopRoutePreset[] => {
  const seenUpstream = new Set<string>();
  return [
    { routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.sonnet, upstreamModel: sonnet },
    { routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.opus, upstreamModel: opus },
    { routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku, upstreamModel: haiku },
  ]
    .map(({ routeId, upstreamModel }) => ({
      routeId,
      upstreamModel,
      labelOverride: upstreamModel,
      supports1m,
    }))
    .filter((route) => {
      if (seenUpstream.has(route.upstreamModel)) {
        return false;
      }
      seenUpstream.add(route.upstreamModel);
      return true;
    });
};

/**
 * Flexem 代理通道的路由映射：Fable 与 Sonnet 映射到同一个上游模型，`brandedRoutes`
 * 会按上游去重只剩三档，所以这里逐档声明四档。
 */
const flexemProxyRoutes = (): ClaudeDesktopRoutePreset[] => [
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.opus,
    upstreamModel: "gpt-6.2-astra",
    labelOverride: "gpt-6.2-astra",
    supports1m: true,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.fable,
    upstreamModel: "gpt-6.2-sol",
    labelOverride: "gpt-6.2-sol",
    supports1m: true,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.sonnet,
    upstreamModel: "gpt-6.2-sol",
    labelOverride: "gpt-6.2-sol",
    supports1m: true,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku,
    upstreamModel: "gpt-6-luna",
    labelOverride: "gpt-6-luna",
    supports1m: true,
  },
  {
    routeId: "claude-opus-5-r2",
    upstreamModel: "gpt-6.3-astra",
    labelOverride: "gpt-6.3-astra",
    supports1m: true,
  },
];

/**
 * Flexem 代理通道的 Claude/Gemini/DeepSeek 路由：与本机 `公司账号-Claude/Gemini/DS`
 * 卡片逐条一致（route ID / 上游模型 / 显示名 / 1M 声明）。三条 Claude 模型路由的
 * 显示名保持为空，让 Desktop 菜单沿用 route ID；其余别名路由显示上游模型名。
 */
const flexemDesktopMixedRoutes = (): ClaudeDesktopRoutePreset[] => [
  {
    routeId: "claude-opus-5-5",
    upstreamModel: "claude-opus-5-5",
    supports1m: true,
  },
  {
    routeId: "claude-opus-5-r2",
    upstreamModel: "gemini-4-hydrogen",
    labelOverride: "gemini-4-hydrogen",
    supports1m: true,
  },
  {
    routeId: "claude-opus-5-r3",
    upstreamModel: "gemini-4-neon",
    labelOverride: "gemini-4-neon",
    supports1m: true,
  },
  {
    routeId: "claude-opus-5-r4",
    upstreamModel: "gemini-4-carbon",
    labelOverride: "gemini-4-carbon",
    supports1m: true,
  },
  {
    routeId: "claude-opus-5-r5",
    upstreamModel: "gemini-4-argon",
    labelOverride: "gemini-4-argon",
    supports1m: true,
  },
  {
    routeId: "claude-opus-5-r6",
    upstreamModel: "gemini-3.8-flash",
    labelOverride: "gemini-3.8-flash",
    supports1m: true,
  },
  {
    routeId: "claude-opus-5-r7",
    upstreamModel: "deepseek-v4-pro",
    labelOverride: "deepseek-v4-pro",
    supports1m: true,
  },
  {
    routeId: "claude-fable-5-2",
    upstreamModel: "claude-fable-5-2",
    supports1m: true,
  },
  {
    routeId: "claude-sonnet-5-5",
    upstreamModel: "claude-sonnet-5-5",
    supports1m: true,
  },
  {
    routeId: "claude-haiku-5-5",
    upstreamModel: "deepseek-flash",
    labelOverride: "deepseek-flash",
    supports1m: true,
  },
];

export const claudeDesktopProviderPresets: ClaudeDesktopProviderPreset[] = [
  {
    name: "Claude Desktop Official",
    websiteUrl: "https://claude.com/download",
    category: "official",
    baseUrl: "",
    mode: "direct",
    apiFormat: "anthropic",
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
    category: "third_party",
    baseUrl: "https://api.githubcopilot.com",
    mode: "proxy",
    apiFormat: "openai_chat",
    providerType: "github_copilot",
    requiresOAuth: true,
    modelRoutes: brandedRoutes(
      "claude-sonnet-5",
      "claude-sonnet-5",
      "claude-haiku-4.5",
    ),
    icon: "github",
    iconColor: "#000000",
  },
  {
    name: "Codex",
    websiteUrl: "https://openai.com/chatgpt/pricing",
    category: "third_party",
    baseUrl: "https://chatgpt.com/backend-api/codex",
    mode: "proxy",
    apiFormat: "openai_responses",
    providerType: "codex_oauth",
    requiresOAuth: true,
    modelRoutes: brandedRoutes("gpt-5.6-sol", "gpt-5.6-sol", "gpt-5.6-luna"),
    icon: "openai",
    iconColor: "#000000",
  },
  {
    // Flexem 公司账号 - Claude 通道：直连，三档同名映射（直连不允许 routeId 与上游
    // 模型不同），模型名与 Claude Code 参考卡一致。
    name: "Flexem-Claude",
    websiteUrl: "https://chat.fbox360.com/",
    apiKeyUrl: "https://chat.fbox360.com/",
    category: "third_party",
    baseUrl: "https://ag.fbox360.com/v1/code/completion",
    mode: "direct",
    apiFormat: "anthropic",
    theme: { icon: "generic" },
    modelRoutes: [
      {
        routeId: "claude-opus-5-5",
        upstreamModel: "claude-opus-5-5",
        supports1m: true,
      },
      {
        routeId: "claude-fable-5-2",
        upstreamModel: "claude-fable-5-2",
        supports1m: true,
      },
      {
        routeId: "claude-sonnet-5-5",
        upstreamModel: "claude-sonnet-5-5",
        supports1m: true,
      },
    ],
  },
  {
    // Flexem 公司账号 - Claude/Gemini/DS 通道：本地路由，10 条路由与本机
    // `公司账号-Claude/Gemini/DS` 卡片一致；地址填 Claude 原生通道前缀，非完整端点。
    name: "Flexem-Claude/Gemini/DS",
    websiteUrl: "https://chat.fbox360.com/",
    apiKeyUrl: "https://chat.fbox360.com/",
    category: "third_party",
    baseUrl: "https://ag.fbox360.com/v1/code/completion",
    mode: "proxy",
    apiFormat: "anthropic",
    theme: { icon: "generic" },
    modelRoutes: flexemDesktopMixedRoutes(),
  },
  {
    // Flexem 公司账号 - GPT 通道：本地路由，四档映射到 3 个 GPT 上游模型；
    // 地址是完整端点（isFullUrl）。
    name: "Flexem-GPT",
    websiteUrl: "https://chat.fbox360.com/",
    apiKeyUrl: "https://chat.fbox360.com/",
    category: "third_party",
    baseUrl: "https://ag.fbox360.com/v1/codex/responses",
    mode: "proxy",
    apiFormat: "openai_responses",
    isFullUrl: true,
    theme: { icon: "generic" },
    modelRoutes: flexemProxyRoutes(),
  },
];
