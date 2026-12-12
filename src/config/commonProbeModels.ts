import { providerPresets as claudePresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";

export type ProbeVendorId = "claude" | "gpt" | "gemini" | "deepseek";

export interface CommonProbeModelGroup {
  vendor: ProbeVendorId;
  label: string;
  models: string[];
}

const BUILTIN_VENDOR_MODELS: Record<ProbeVendorId, string[]> = {
  claude: [
    "claude-opus-4-6",
    "claude-sonnet-4-6",
    "claude-haiku-4-5",
    "claude-opus-4-5",
    "claude-sonnet-4-5",
    "claude-3-7-sonnet-20250219",
  ],
  gpt: [
    "gpt-6.3-astra",
    "gpt-6.2-astra",
    "gpt-6.2-sol",
    "gpt-6-luna",
    "gpt-5.4",
    "gpt-5.3-codex",
    "gpt-5.2",
    "gpt-4.1",
    "gpt-4o",
    "o3",
    "o4-mini",
  ],
  gemini: [
    "gemini-2.5-pro",
    "gemini-2.5-flash",
    "gemini-2.5-flash-lite",
    "gemini-3-pro-preview",
    "gemini-3-flash-preview",
  ],
  deepseek: [
    "deepseek-chat",
    "deepseek-reasoner",
    "deepseek-v3",
    "deepseek-r1",
  ],
};

const VENDOR_LABELS: Record<ProbeVendorId, string> = {
  claude: "Claude",
  gpt: "GPT",
  gemini: "Gemini",
  deepseek: "DeepSeek",
};

function classifyVendor(model: string): ProbeVendorId | null {
  const lower = model.trim().toLowerCase();
  if (!lower) return null;
  if (lower.startsWith("claude")) return "claude";
  if (
    lower.startsWith("gpt") ||
    lower.startsWith("o1") ||
    lower.startsWith("o3") ||
    lower.startsWith("o4") ||
    lower.startsWith("codex")
  ) {
    return "gpt";
  }
  if (lower.startsWith("gemini")) return "gemini";
  if (lower.startsWith("deepseek")) return "deepseek";
  return null;
}

function collectPresetModels(): string[] {
  const collected: string[] = [];

  for (const preset of claudePresets) {
    for (const item of preset.stackModels ?? []) {
      collected.push(item.model);
    }
  }
  for (const preset of codexProviderPresets) {
    for (const item of preset.modelCatalog ?? []) {
      collected.push(item.model);
    }
  }
  for (const preset of claudeDesktopProviderPresets) {
    for (const route of preset.modelRoutes ?? []) {
      collected.push(route.upstreamModel);
    }
  }

  return collected;
}

let cachedGroups: CommonProbeModelGroup[] | null = null;

/**
 * 返回按常见厂商分组的探测候选模型列表（内置主流模型 + 预设中已收录模型，去重保序）。
 */
export function getCommonProbeModelGroups(): CommonProbeModelGroup[] {
  if (cachedGroups) {
    return cachedGroups;
  }

  const buckets: Record<ProbeVendorId, string[]> = {
    claude: [],
    gpt: [],
    gemini: [],
    deepseek: [],
  };
  const seen: Record<ProbeVendorId, Set<string>> = {
    claude: new Set(),
    gpt: new Set(),
    gemini: new Set(),
    deepseek: new Set(),
  };

  const pushModel = (vendor: ProbeVendorId, raw: string) => {
    const trimmed = raw.trim().replace(/\[1m\]$/i, "");
    if (!trimmed || seen[vendor].has(trimmed)) return;
    seen[vendor].add(trimmed);
    buckets[vendor].push(trimmed);
  };

  (Object.keys(BUILTIN_VENDOR_MODELS) as ProbeVendorId[]).forEach((vendor) => {
    for (const model of BUILTIN_VENDOR_MODELS[vendor]) {
      pushModel(vendor, model);
    }
  });

  for (const model of collectPresetModels()) {
    const vendor = classifyVendor(model);
    if (vendor) {
      pushModel(vendor, model);
    }
  }

  cachedGroups = (["claude", "gpt", "gemini", "deepseek"] as ProbeVendorId[]).map(
    (vendor) => ({
      vendor,
      label: VENDOR_LABELS[vendor],
      models: buckets[vendor],
    }),
  );

  return cachedGroups;
}
