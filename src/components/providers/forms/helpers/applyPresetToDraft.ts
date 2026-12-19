import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import type { ClaudeDesktopProviderPreset } from "@/config/claudeDesktopProviderPresets";
import type {
  ClaudeApiKeyField,
  ClaudeStackModel,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
} from "@/types";
import type { ClaudeReasoningEffortChoice } from "../ClaudeReasoningEffortField";
import { applyTemplateValues } from "@/utils/providerConfigUtils";
import {
  extractCodexBaseUrl,
  extractCodexModelName,
  extractCodexTopLevelInt,
  extractCodexWireApi,
  setCodexBaseUrl,
  setCodexModelName,
  setCodexTopLevelInt,
  setCodexWireApi,
} from "@/utils/codexConfigUtils";

export interface PresetApplyFields {
  /** 更新模型列表、默认模型与思考档位等模型配置 */
  models: boolean;
  /** 更新 API 端点 URL、上游协议格式、完整 URL 开关与鉴权字段名 */
  endpoint: boolean;
  /** 更新官网链接与图标配色 */
  identity: boolean;
  /** 更新卡片名称（默认不勾选） */
  name: boolean;
}

export const DEFAULT_PRESET_APPLY_FIELDS: PresetApplyFields = {
  models: true,
  endpoint: true,
  identity: true,
  name: false,
};

const CLAUDE_MODEL_ENV_KEYS = [
  "ANTHROPIC_MODEL",
  "ANTHROPIC_REASONING_MODEL",
  "ANTHROPIC_DEFAULT_OPUS_MODEL",
  "ANTHROPIC_DEFAULT_SONNET_MODEL",
  "ANTHROPIC_DEFAULT_HAIKU_MODEL",
  "CLAUDE_CODE_SUBAGENT_MODEL",
  "CLAUDE_CODE_SUBAGENT_MODEL_FORCE",
] as const;

export interface ClaudeDraftSnapshot {
  name: string;
  websiteUrl: string;
  icon: string;
  iconColor: string;
  settingsConfig: Record<string, unknown>;
  apiFormat: "anthropic" | "openai_chat" | "openai_responses" | "gemini_native";
  apiKeyField: ClaudeApiKeyField;
  isFullUrl: boolean;
  stackModels: ClaudeStackModel[] | null;
  claudeReasoningEffort: ClaudeReasoningEffortChoice;
  claudeSubagentReasoningEffort: string;
}

export function mergeClaudePresetDraft(
  current: ClaudeDraftSnapshot,
  preset: ProviderPreset,
  fields: PresetApplyFields,
  presetDisplayName?: string,
): ClaudeDraftSnapshot {
  const templated = applyTemplateValues(
    preset.settingsConfig,
    preset.templateValues,
  ) as Record<string, unknown>;
  const presetEnv = ((templated.env as Record<string, unknown>) ??
    {}) as Record<string, unknown>;

  const currentSettings = structuredClone(current.settingsConfig ?? {});
  const nextEnv = {
    ...((currentSettings.env as Record<string, unknown>) ?? {}),
  };

  let nextApiFormat = current.apiFormat;
  let nextApiKeyField = current.apiKeyField;
  let nextIsFullUrl = current.isFullUrl;

  if (fields.endpoint) {
    if (typeof presetEnv.ANTHROPIC_BASE_URL === "string") {
      nextEnv.ANTHROPIC_BASE_URL = presetEnv.ANTHROPIC_BASE_URL;
    } else if (!presetEnv.ANTHROPIC_BASE_URL) {
      delete nextEnv.ANTHROPIC_BASE_URL;
    }
    nextApiFormat = preset.apiFormat ?? "anthropic";
    nextApiKeyField = preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN";
    nextIsFullUrl = Boolean(preset.isFullUrl);
  }

  let nextStackModels = current.stackModels;
  let nextReasoning = current.claudeReasoningEffort;
  let nextSubagentReasoning = current.claudeSubagentReasoningEffort;

  if (fields.models) {
    for (const key of CLAUDE_MODEL_ENV_KEYS) {
      if (presetEnv[key] !== undefined) {
        nextEnv[key] = presetEnv[key];
      } else {
        delete nextEnv[key];
      }
    }
    nextStackModels = preset.stackModels
      ? preset.stackModels.map((item) => ({ ...item }))
      : null;
    nextReasoning = "auto";
    nextSubagentReasoning = preset.claudeSubagentReasoningEffort ?? "";
  }

  currentSettings.env = nextEnv;

  return {
    name: fields.name ? (presetDisplayName ?? preset.name) : current.name,
    websiteUrl: fields.identity
      ? (preset.websiteUrl ?? "")
      : current.websiteUrl,
    icon: fields.identity ? (preset.icon ?? "") : current.icon,
    iconColor: fields.identity ? (preset.iconColor ?? "") : current.iconColor,
    settingsConfig: currentSettings,
    apiFormat: nextApiFormat,
    apiKeyField: nextApiKeyField,
    isFullUrl: nextIsFullUrl,
    stackModels: nextStackModels,
    claudeReasoningEffort: nextReasoning,
    claudeSubagentReasoningEffort: nextSubagentReasoning,
  };
}

export interface CodexDraftSnapshot {
  name: string;
  websiteUrl: string;
  icon: string;
  iconColor: string;
  auth: Record<string, unknown>;
  config: string;
  modelCatalog: CodexCatalogModel[];
  apiFormat: "anthropic" | "openai_chat" | "openai_responses" | "gemini_native";
  codexChatReasoning: CodexChatReasoning;
  promptCacheRouting: PromptCacheRoutingMode;
}

export function mergeCodexPresetDraft(
  current: CodexDraftSnapshot,
  preset: CodexProviderPreset,
  fields: PresetApplyFields,
  presetDisplayName?: string,
): CodexDraftSnapshot {
  const presetConfig = preset.config ?? "";
  let nextConfig = current.config;
  let nextCatalog = current.modelCatalog;
  let nextApiFormat = current.apiFormat;
  let nextChatReasoning = current.codexChatReasoning;
  let nextCacheRouting = current.promptCacheRouting;

  if (fields.endpoint) {
    const presetBaseUrl = extractCodexBaseUrl(presetConfig);
    if (presetBaseUrl) {
      nextConfig = setCodexBaseUrl(nextConfig, presetBaseUrl);
    }
    const presetWireApi = extractCodexWireApi(presetConfig);
    if (presetWireApi === "chat" || presetWireApi === "responses") {
      nextConfig = setCodexWireApi(nextConfig, presetWireApi);
    }
    nextApiFormat =
      preset.apiFormat ??
      (presetWireApi === "chat"
        ? "openai_chat"
        : presetWireApi === "anthropic"
          ? "anthropic"
          : presetWireApi === "responses"
            ? "openai_responses"
            : "openai_responses");
    nextChatReasoning = preset.codexChatReasoning ?? {};
    nextCacheRouting = preset.promptCacheRouting ?? "auto";
  }

  if (fields.models) {
    const presetModel = extractCodexModelName(presetConfig);
    if (presetModel) {
      nextConfig = setCodexModelName(nextConfig, presetModel);
    }
    const contextWindow = extractCodexTopLevelInt(
      presetConfig,
      "model_context_window",
    );
    if (contextWindow !== undefined) {
      nextConfig = setCodexTopLevelInt(
        nextConfig,
        "model_context_window",
        contextWindow,
      );
    }
    const autoCompact = extractCodexTopLevelInt(
      presetConfig,
      "model_auto_compact_token_limit",
    );
    if (autoCompact !== undefined) {
      nextConfig = setCodexTopLevelInt(
        nextConfig,
        "model_auto_compact_token_limit",
        autoCompact,
      );
    }
    nextCatalog = (preset.modelCatalog ?? []).map((item) => ({ ...item }));
  }

  return {
    name: fields.name ? (presetDisplayName ?? preset.name) : current.name,
    websiteUrl: fields.identity
      ? (preset.websiteUrl ?? "")
      : current.websiteUrl,
    icon: fields.identity ? (preset.icon ?? "") : current.icon,
    iconColor: fields.identity ? (preset.iconColor ?? "") : current.iconColor,
    // 始终保留用户原有的 auth（包含 OPENAI_API_KEY）
    auth: structuredClone(current.auth ?? {}),
    config: nextConfig,
    modelCatalog: nextCatalog,
    apiFormat: nextApiFormat,
    codexChatReasoning: nextChatReasoning,
    promptCacheRouting: nextCacheRouting,
  };
}

export interface GeminiDraftSnapshot {
  name: string;
  websiteUrl: string;
  icon: string;
  iconColor: string;
  env: Record<string, string>;
  config: Record<string, unknown>;
}

export function mergeGeminiPresetDraft(
  current: GeminiDraftSnapshot,
  preset: GeminiProviderPreset,
  fields: PresetApplyFields,
  presetDisplayName?: string,
): GeminiDraftSnapshot {
  const settings = (preset.settingsConfig ?? {}) as {
    env?: Record<string, string>;
    config?: Record<string, unknown>;
  };
  const presetEnv = settings.env ?? {};
  const nextEnv = { ...(current.env ?? {}) };
  let nextConfig = structuredClone(current.config ?? {});

  if (fields.endpoint) {
    if (presetEnv.GOOGLE_GEMINI_BASE_URL) {
      nextEnv.GOOGLE_GEMINI_BASE_URL = presetEnv.GOOGLE_GEMINI_BASE_URL;
    } else {
      delete nextEnv.GOOGLE_GEMINI_BASE_URL;
    }
  }

  if (fields.models) {
    if (presetEnv.GEMINI_MODEL) {
      nextEnv.GEMINI_MODEL = presetEnv.GEMINI_MODEL;
    } else {
      delete nextEnv.GEMINI_MODEL;
    }
    if (settings.config) {
      nextConfig = structuredClone(settings.config);
    }
  }

  return {
    name: fields.name ? (presetDisplayName ?? preset.name) : current.name,
    websiteUrl: fields.identity
      ? (preset.websiteUrl ?? "")
      : current.websiteUrl,
    icon: fields.identity ? (preset.icon ?? "") : current.icon,
    iconColor: fields.identity ? (preset.iconColor ?? "") : current.iconColor,
    env: nextEnv,
    config: nextConfig,
  };
}

export interface DesktopRouteRowSnapshot {
  routeId: string;
  model: string;
  labelOverride: string;
  supports1m: boolean;
}

export interface ClaudeDesktopDraftSnapshot {
  name: string;
  websiteUrl: string;
  icon: string;
  iconColor: string;
  baseUrl: string;
  apiFormat: "anthropic" | "openai_chat" | "openai_responses" | "gemini_native";
  apiKeyField: ClaudeApiKeyField;
  isFullUrl: boolean;
  mode: "direct" | "proxy";
  reasoningEffort: ClaudeReasoningEffortChoice;
  directRoutes: DesktopRouteRowSnapshot[];
  proxyRoutes: DesktopRouteRowSnapshot[];
}

export function mergeClaudeDesktopPresetDraft(
  current: ClaudeDesktopDraftSnapshot,
  preset: ClaudeDesktopProviderPreset,
  fields: PresetApplyFields,
  presetDisplayName?: string,
): ClaudeDesktopDraftSnapshot {
  const nextMode = fields.endpoint ? (preset.mode ?? "direct") : current.mode;

  let nextDirectRoutes = current.directRoutes;
  let nextProxyRoutes = current.proxyRoutes;
  if (fields.models && preset.modelRoutes) {
    const mapped: DesktopRouteRowSnapshot[] = preset.modelRoutes.map(
      (route) => ({
        routeId: route.routeId,
        model: route.upstreamModel,
        labelOverride: route.labelOverride ?? "",
        supports1m: Boolean(route.supports1m),
      }),
    );
    if (nextMode === "proxy") {
      nextProxyRoutes = mapped;
    } else {
      nextDirectRoutes = mapped;
    }
  }

  return {
    name: fields.name ? (presetDisplayName ?? preset.name) : current.name,
    websiteUrl: fields.identity
      ? (preset.websiteUrl ?? "")
      : current.websiteUrl,
    icon: fields.identity ? (preset.icon ?? "") : current.icon,
    iconColor: fields.identity ? (preset.iconColor ?? "") : current.iconColor,
    baseUrl: fields.endpoint ? (preset.baseUrl ?? "") : current.baseUrl,
    apiFormat: fields.endpoint
      ? (preset.apiFormat ?? "anthropic")
      : current.apiFormat,
    apiKeyField: fields.endpoint
      ? (preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN")
      : current.apiKeyField,
    isFullUrl: fields.endpoint ? Boolean(preset.isFullUrl) : current.isFullUrl,
    mode: nextMode,
    reasoningEffort: fields.endpoint ? "auto" : current.reasoningEffort,
    directRoutes: nextDirectRoutes,
    proxyRoutes: nextProxyRoutes,
  };
}
