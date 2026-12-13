// 把各应用预设里手工核实过的模型参数整理成 `PresetModelSource`，作为表单补全
// 模型参数时的第一优先级（见 `resolveModelMetadata`）。热更新后的有效 Codex
// 预设变化时自动重算。

import {
  positiveInteger,
  stringList,
  type KnownModelMetadata,
  type PresetModelSource,
} from "@/lib/modelMetadata";
import { extractCodexBaseUrl } from "@/utils/codexConfigUtils";
import type { CodexProviderPreset } from "./codexProviderPresets";
import { getEffectiveCodexPresets } from "@/lib/presetRegistry";

function compact(metadata: KnownModelMetadata): KnownModelMetadata | null {
  const entries = Object.entries(metadata).filter(
    ([, value]) => value !== undefined,
  );
  return entries.length > 0
    ? (Object.fromEntries(entries) as KnownModelMetadata)
    : null;
}

function buildSources<M>(
  endpoints: (string | undefined)[],
  models: Iterable<readonly [string, M]>,
  toMetadata: (model: M) => KnownModelMetadata,
): PresetModelSource[] {
  const map = new Map<string, KnownModelMetadata>();
  for (const [id, model] of models) {
    const metadata = id ? compact(toMetadata(model)) : null;
    if (metadata) map.set(id, metadata);
  }
  if (map.size === 0) return [];
  return [...new Set(endpoints.filter((url): url is string => !!url))].map(
    (baseUrl) => ({ baseUrl, models: map }),
  );
}

export function buildCodexPresetModelSources(
  presets: readonly CodexProviderPreset[],
): PresetModelSource[] {
  return presets.flatMap((preset) =>
    buildSources(
      [
        extractCodexBaseUrl(preset.config),
        ...(preset.endpointCandidates ?? []),
      ],
      (preset.modelCatalog ?? []).map((row) => [row.model, row] as const),
      (row) => ({
        contextWindow: positiveInteger(row.contextWindow),
        reasoningEfforts: stringList(row.reasoningLevels),
        inputModalities: stringList(row.inputModalities),
      }),
    ),
  );
}

let cachedPresets: readonly CodexProviderPreset[] | null = null;
let cachedSources: PresetModelSource[] | null = null;

/**
 * 按当前有效 Codex 预设数组引用记忆化：预设未变时严格返回同一引用，
 * 热更新写入新数组后自动重算。
 */
export function codexPresetModelSources(): PresetModelSource[] {
  const presets = getEffectiveCodexPresets();
  if (cachedSources && cachedPresets === presets) {
    return cachedSources;
  }
  cachedPresets = presets;
  cachedSources = buildCodexPresetModelSources(presets);
  return cachedSources;
}
