import { useMemo } from "react";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { ClaudeDesktopProviderPreset } from "@/config/claudeDesktopProviderPresets";
import {
  getEffectiveClaudeDesktopPresets,
  getEffectiveClaudePresets,
  getEffectiveCodexPresets,
  getEffectiveRemoteCommonProbeModels,
  useEffectiveClaudeDesktopPresets,
  useEffectiveClaudePresets,
  useEffectiveCodexPresets,
  useEffectiveRemoteCommonProbeModels,
} from "@/lib/presetRegistry";

export type ProbeVendorId = "claude" | "gpt" | "gemini" | "deepseek";

/** 已知厂商，或远端清单带来的独立分组 `remote:<分组名>`。 */
export type ProbeVendorKey = ProbeVendorId | `remote:${string}`;

export interface CommonProbeModelGroup {
  vendor: ProbeVendorKey;
  label: string;
  models: string[];
}

const KNOWN_VENDORS: ProbeVendorId[] = ["claude", "gpt", "gemini", "deepseek"];

const BUILTIN_VENDOR_MODELS: Record<ProbeVendorId, string[]> = {
  claude: [
    "claude-opus-5-6",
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
    "gemini-helium",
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

export interface CommonProbeModelSourceOptions {
  claudePresets: readonly ProviderPreset[];
  codexPresets: readonly CodexProviderPreset[];
  claudeDesktopPresets: readonly ClaudeDesktopProviderPreset[];
  remoteCommonProbeModels?: Record<string, string[]> | null;
}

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

/** 远端分组名灵活映射：`OpenAI (GPT)`、`anthropic`、`google` 等都能归到已知厂商。 */
function vendorForGroupName(group: string): ProbeVendorId | null {
  const lower = group.trim().toLowerCase();
  if (!lower) return null;
  if (lower.includes("claude") || lower.includes("anthropic")) {
    return "claude";
  }
  if (lower.includes("gpt") || lower.includes("openai")) return "gpt";
  if (lower.includes("gemini") || lower.includes("google")) return "gemini";
  if (lower.includes("deepseek")) return "deepseek";
  return null;
}

/** 按常见厂商分组聚合内置主流模型、预设已收录模型与远端探针候选，去重保序。 */
export function buildCommonProbeModelGroups({
  claudePresets,
  codexPresets,
  claudeDesktopPresets,
  remoteCommonProbeModels,
}: CommonProbeModelSourceOptions): CommonProbeModelGroup[] {
  const groups = new Map<ProbeVendorKey, { label: string; models: string[] }>();
  const seen = new Set<string>();

  const ensureGroup = (key: ProbeVendorKey, label: string) => {
    let group = groups.get(key);
    if (!group) {
      group = { label, models: [] };
      groups.set(key, group);
    }
    return group;
  };

  const pushModel = (key: ProbeVendorKey, label: string, raw: string) => {
    const trimmed = raw.trim().replace(/\[1m\]$/i, "");
    if (!trimmed || seen.has(trimmed)) return;
    seen.add(trimmed);
    ensureGroup(key, label).models.push(trimmed);
  };

  for (const vendor of KNOWN_VENDORS) {
    const label = VENDOR_LABELS[vendor];
    ensureGroup(vendor, label);
    for (const model of BUILTIN_VENDOR_MODELS[vendor]) {
      pushModel(vendor, label, model);
    }
  }

  const collected: string[] = [];
  for (const preset of claudePresets) {
    for (const item of preset.stackModels ?? []) {
      collected.push(item.model);
    }
  }
  for (const preset of codexPresets) {
    for (const item of preset.modelCatalog ?? []) {
      collected.push(item.model);
    }
  }
  for (const preset of claudeDesktopPresets) {
    for (const route of preset.modelRoutes ?? []) {
      collected.push(route.upstreamModel);
    }
  }
  for (const model of collected) {
    const vendor = classifyVendor(model);
    if (vendor) {
      pushModel(vendor, VENDOR_LABELS[vendor], model);
    }
  }

  for (const [groupName, models] of Object.entries(
    remoteCommonProbeModels ?? {},
  )) {
    const knownVendor = vendorForGroupName(groupName);
    for (const model of models) {
      if (knownVendor) {
        pushModel(knownVendor, VENDOR_LABELS[knownVendor], model);
        continue;
      }
      const classified = classifyVendor(model);
      if (classified) {
        pushModel(classified, VENDOR_LABELS[classified], model);
      } else {
        pushModel(`remote:${groupName}`, groupName, model);
      }
    }
  }

  return [...groups].map(([vendor, group]) => ({
    vendor,
    label: group.label,
    models: group.models,
  }));
}

let cachedGroups: CommonProbeModelGroup[] | null = null;
let cachedInputs: CommonProbeModelSourceOptions | null = null;

/**
 * 返回按常见厂商分组的探测候选模型列表（内置主流模型 + 预设中已收录模型 +
 * 远端增量候选，去重保序）。输入引用不变时返回同一数组。
 */
export function getCommonProbeModelGroups(): CommonProbeModelGroup[] {
  const inputs: CommonProbeModelSourceOptions = {
    claudePresets: getEffectiveClaudePresets(),
    codexPresets: getEffectiveCodexPresets(),
    claudeDesktopPresets: getEffectiveClaudeDesktopPresets(),
    remoteCommonProbeModels: getEffectiveRemoteCommonProbeModels(),
  };
  if (
    cachedGroups &&
    cachedInputs &&
    cachedInputs.claudePresets === inputs.claudePresets &&
    cachedInputs.codexPresets === inputs.codexPresets &&
    cachedInputs.claudeDesktopPresets === inputs.claudeDesktopPresets &&
    cachedInputs.remoteCommonProbeModels === inputs.remoteCommonProbeModels
  ) {
    return cachedGroups;
  }
  cachedGroups = buildCommonProbeModelGroups(inputs);
  cachedInputs = inputs;
  return cachedGroups;
}

/** 响应式版本：预设热更新后探针候选列表立即重算。 */
export function useCommonProbeModelGroups(): CommonProbeModelGroup[] {
  const claudePresets = useEffectiveClaudePresets();
  const codexPresets = useEffectiveCodexPresets();
  const claudeDesktopPresets = useEffectiveClaudeDesktopPresets();
  const remoteCommonProbeModels = useEffectiveRemoteCommonProbeModels();

  return useMemo(
    () =>
      buildCommonProbeModelGroups({
        claudePresets,
        codexPresets,
        claudeDesktopPresets,
        remoteCommonProbeModels,
      }),
    [
      claudePresets,
      codexPresets,
      claudeDesktopPresets,
      remoteCommonProbeModels,
    ],
  );
}
