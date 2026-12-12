import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { isOAuthProviderType } from "@/config/constants";
import { isOfficialAccount } from "@/utils/providerCapabilities";
import { extractCodexModelName } from "@/utils/codexConfigUtils";

const CLAUDE_ENV_MODEL_KEYS = [
  "ANTHROPIC_MODEL",
  "ANTHROPIC_REASONING_MODEL",
  "ANTHROPIC_DEFAULT_OPUS_MODEL",
  "ANTHROPIC_DEFAULT_SONNET_MODEL",
  "ANTHROPIC_DEFAULT_HAIKU_MODEL",
  "CLAUDE_CODE_SUBAGENT_MODEL",
] as const;

const SUPPORTED_PROBE_APPS = new Set<AppId>([
  "claude",
  "codex",
  "claude-desktop",
  "agy",
]);

function stripClaude1mSuffix(model: string): string {
  return model.trim().replace(/\[1m\]$/i, "").trim();
}

function pushUnique(target: string[], seen: Set<string>, raw: unknown): void {
  if (typeof raw !== "string") return;
  const trimmed = raw.trim();
  if (!trimmed || seen.has(trimmed)) return;
  seen.add(trimmed);
  target.push(trimmed);
}

/**
 * 判断供应商卡片是否支持在右侧直接发起「模型连通性测试」。
 *
 * 排除官方卡、托管 OAuth 卡以及暂未接入后端适配器的应用。
 */
export function supportsModelConnectivityTest(
  appId: AppId,
  provider: Pick<Provider, "id" | "category" | "meta" | "settingsConfig">,
): boolean {
  if (!SUPPORTED_PROBE_APPS.has(appId)) {
    return false;
  }
  if (isOfficialAccount(appId, provider) || provider.category === "official") {
    return false;
  }
  if (provider.meta?.authBinding?.source === "managed_account") {
    return false;
  }
  const providerType = provider.meta?.providerType;
  if (
    providerType === "github_copilot" ||
    providerType === "codex_oauth" ||
    isOAuthProviderType(providerType)
  ) {
    return false;
  }
  return true;
}

/**
 * 从已保存的供应商卡片中提取去重后的模型 ID 列表，供模型连通性测试弹窗使用。
 */
export function extractProviderModels(
  appId: AppId,
  provider: Pick<Provider, "meta" | "settingsConfig">,
): string[] {
  const models: string[] = [];
  const seen = new Set<string>();
  const settings = (provider.settingsConfig ?? {}) as Record<string, unknown>;
  const env = (settings.env ?? {}) as Record<string, unknown>;

  if (appId === "claude") {
    for (const item of provider.meta?.stackModels ?? []) {
      pushUnique(models, seen, stripClaude1mSuffix(item.model));
    }
    for (const key of CLAUDE_ENV_MODEL_KEYS) {
      const val = env[key];
      if (typeof val === "string") {
        pushUnique(models, seen, stripClaude1mSuffix(val));
      }
    }
    return models;
  }

  if (appId === "codex") {
    const catalog = settings.modelCatalog as
      | { models?: Array<{ model?: unknown }>; autoReviewModel?: unknown }
      | undefined;
    for (const item of catalog?.models ?? []) {
      pushUnique(models, seen, item?.model);
    }
    if (typeof settings.config === "string") {
      pushUnique(models, seen, extractCodexModelName(settings.config));
    }
    pushUnique(models, seen, catalog?.autoReviewModel);
    return models;
  }

  if (appId === "claude-desktop") {
    const routes = provider.meta?.claudeDesktopModelRoutes ?? {};
    for (const [routeId, route] of Object.entries(routes)) {
      const upstream =
        typeof route?.model === "string" && route.model.trim()
          ? route.model
          : routeId;
      pushUnique(models, seen, stripClaude1mSuffix(upstream));
    }
    for (const key of CLAUDE_ENV_MODEL_KEYS) {
      const val = env[key];
      if (typeof val === "string") {
        pushUnique(models, seen, stripClaude1mSuffix(val));
      }
    }
    return models;
  }

  if (appId === "agy") {
    pushUnique(models, seen, env.GEMINI_MODEL);
    pushUnique(models, seen, settings.model);
    return models;
  }

  pushUnique(models, seen, settings.model);
  return models;
}
