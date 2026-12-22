import { afterEach, describe, expect, it } from "vitest";
import {
  BUILTIN_PRESET_MANIFEST_VERSION,
  getEffectiveClaudePresets,
  getEffectiveClaudeDesktopPresets,
  getEffectiveCodexPresets,
  getEffectiveGeminiPresets,
  getEffectivePresetMeta,
  getEffectiveSearchAliases,
  getEffectiveSortWeights,
  mergeAppPresets,
  mergeSearchAliases,
  mergeSortWeights,
  resetRemotePresetsStore,
  resolvePresetById,
  setRemotePresetsPayload,
} from "@/lib/presetRegistry";
import { getCommonProbeModelGroups } from "@/config/commonProbeModels";
import { codexPresetModelSources } from "@/config/presetModelMetadata";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { PRESET_SEARCH_ALIASES } from "@/config/presetSearchAliases";
import { PRESET_SORT_WEIGHTS } from "@/config/presetSortOrder";
import type {
  RemotePresetManifest,
  RemotePresetsPayload,
} from "@/lib/api/preset-sync";

function makePayload(
  manifest: RemotePresetManifest | null,
  version = "2026.12.13.2",
): RemotePresetsPayload {
  return {
    manifest,
    effectiveVersion: manifest ? version : BUILTIN_PRESET_MANIFEST_VERSION,
    builtinVersion: BUILTIN_PRESET_MANIFEST_VERSION,
    source: manifest ? "remote" : "builtin",
    sourceUrl:
      "https://raw.githubusercontent.com/dooooraemon/cc-switch-mine/main/presets/manifest.json",
    fetchedAt: manifest ? 1000 : null,
    lastCheckedAt: 2000,
    notes: manifest?.notes ?? null,
  };
}

afterEach(() => {
  resetRemotePresetsStore();
});

describe("mergeAppPresets", () => {
  const builtin = [
    { name: "Alpha", value: 1 },
    { name: "Beta", value: 2 },
    { name: "Gamma", value: 3, hidden: true },
  ];

  it("returns the builtin array reference when there is no override", () => {
    expect(mergeAppPresets(builtin)).toBe(builtin);
    expect(mergeAppPresets(builtin, {})).toBe(builtin);
    expect(mergeAppPresets(builtin, { upsert: [], hide: [] })).toBe(builtin);
  });

  it("overwrites same names in place, hides without deleting, appends new names", () => {
    const merged = mergeAppPresets(builtin, {
      hide: ["Beta"],
      upsert: [
        { name: "Alpha", value: 10 },
        { name: "Delta", value: 4 },
      ],
    });

    expect(merged.map((item) => item.name)).toEqual([
      "Alpha",
      "Beta",
      "Gamma",
      "Delta",
    ]);
    expect(merged[0]).toMatchObject({ name: "Alpha", value: 10 });
    expect(merged[1]).toMatchObject({
      name: "Beta",
      value: 2,
      hidden: true,
    });
    expect(merged[2]).toMatchObject({ name: "Gamma", hidden: true });
    expect(merged[3]).toMatchObject({ name: "Delta", value: 4 });
    // 深拷贝：不改动内置数组
    expect(builtin[0]).toMatchObject({ value: 1 });
    expect(builtin[1].hidden).toBeUndefined();
  });
});

describe("search aliases and sort weights", () => {
  const aliases = { Alpha: "a" };
  const weights = { Alpha: -10 };

  it("returns original references when there is no override", () => {
    expect(mergeSearchAliases(aliases)).toBe(aliases);
    expect(mergeSearchAliases(aliases, {})).toBe(aliases);
    expect(mergeSortWeights(weights)).toBe(weights);
    expect(mergeSortWeights(weights, {})).toBe(weights);
  });

  it("shallow-merges remote overrides", () => {
    const mergedAliases = mergeSearchAliases(aliases, { Beta: "b" });
    expect(mergedAliases).toEqual({ Alpha: "a", Beta: "b" });
    expect(mergedAliases).not.toBe(aliases);

    const mergedWeights = mergeSortWeights(weights, { Beta: 5 });
    expect(mergedWeights).toEqual({ Alpha: -10, Beta: 5 });
    expect(mergedWeights).not.toBe(weights);
  });
});

describe("effective preset registry", () => {
  it("falls back to builtin references without a remote manifest", () => {
    expect(getEffectiveClaudePresets()).toBe(providerPresets);
    expect(getEffectiveCodexPresets()).toBe(codexProviderPresets);
    expect(getEffectiveClaudeDesktopPresets()).toBe(
      claudeDesktopProviderPresets,
    );
    expect(getEffectiveGeminiPresets()).toBe(geminiProviderPresets);
    expect(getEffectiveSearchAliases()).toBe(PRESET_SEARCH_ALIASES);
    expect(getEffectiveSortWeights()).toBe(PRESET_SORT_WEIGHTS);
    expect(getEffectivePresetMeta()).toMatchObject({
      effectiveVersion: BUILTIN_PRESET_MANIFEST_VERSION,
      builtinVersion: BUILTIN_PRESET_MANIFEST_VERSION,
      source: "builtin",
      manifestActive: false,
    });
  });

  it("applies per-app upsert/hide patches without shifting indices", () => {
    const claude = providerPresets;
    const hiddenName = claude[0].name;
    const replaced = claude[1];
    const appended = {
      ...claude[2],
      name: "Hot New Claude Preset",
      websiteUrl: "https://hot.example.com",
    };
    const codexReplaced = {
      ...codexProviderPresets[0],
      name: codexProviderPresets[0].name,
      websiteUrl: "https://hot-codex.example.com",
    };

    setRemotePresetsPayload(
      makePayload({
        schemaVersion: 1,
        manifestVersion: "2026.12.13.2",
        claude: {
          hide: [hiddenName],
          upsert: [
            { ...replaced, websiteUrl: "https://replaced.example.com" },
            appended,
          ],
        },
        codex: { upsert: [codexReplaced] },
      }),
    );

    const effectiveClaude = getEffectiveClaudePresets();
    expect(effectiveClaude).toHaveLength(claude.length + 1);
    expect(effectiveClaude[0]).toMatchObject({
      name: hiddenName,
      hidden: true,
    });
    expect(effectiveClaude[1].name).toBe(replaced.name);
    expect(effectiveClaude[1].websiteUrl).toBe("https://replaced.example.com");
    expect(effectiveClaude.at(-1)?.name).toBe("Hot New Claude Preset");

    const effectiveCodex = getEffectiveCodexPresets();
    expect(effectiveCodex).toHaveLength(codexProviderPresets.length);
    expect(effectiveCodex[0].websiteUrl).toBe("https://hot-codex.example.com");

    expect(getEffectivePresetMeta()).toMatchObject({
      effectiveVersion: "2026.12.13.2",
      builtinVersion: BUILTIN_PRESET_MANIFEST_VERSION,
      source: "remote",
      manifestActive: true,
    });
  });

  it("merges remote search aliases and sort weights", () => {
    setRemotePresetsPayload(
      makePayload({
        schemaVersion: 1,
        manifestVersion: "2026.12.13.2",
        searchAliases: { "Hot Preset": "hot alias" },
        sortWeights: { "Hot Preset": -50 },
      }),
    );

    expect(getEffectiveSearchAliases()).toMatchObject({
      "Hot Preset": "hot alias",
    });
    expect(getEffectiveSortWeights()).toMatchObject({ "Hot Preset": -50 });
    // 内置条目仍在
    expect(getEffectiveSearchAliases()).toMatchObject({
      "Claude Official": PRESET_SEARCH_ALIASES["Claude Official"],
    });
  });
});

describe("common probe model groups", () => {
  it("includes Opus 5.6 without a remote manifest and deduplicates remote candidates", () => {
    resetRemotePresetsStore();
    const opus56 = () =>
      getCommonProbeModelGroups()
        .flatMap((group) => group.models)
        .filter((model) => model === "claude-opus-5-6");
    expect(opus56()).toEqual(["claude-opus-5-6"]);
    setRemotePresetsPayload(
      makePayload({
        schemaVersion: 1,
        manifestVersion: "2026.12.22.1",
        commonProbeModels: {
          claude: ["claude-opus-5-6", "claude-opus-5-6[1m]"],
        },
      }),
    );
    expect(opus56()).toEqual(["claude-opus-5-6"]);
  });
  it("includes Helium without a remote manifest and deduplicates remote candidates", () => {
    resetRemotePresetsStore();
    const helium = () =>
      getCommonProbeModelGroups()
        .flatMap((group) => group.models)
        .filter((model) => model === "gemini-helium");
    expect(helium()).toEqual(["gemini-helium"]);
    setRemotePresetsPayload(
      makePayload({
        schemaVersion: 1,
        manifestVersion: "2026.12.19.1",
        commonProbeModels: { gemini: ["gemini-helium", "gemini-helium"] },
      }),
    );
    expect(helium()).toEqual(["gemini-helium"]);
  });
  it("merges remote groups with aliases, auto-classification and dedupe", () => {
    setRemotePresetsPayload(
      makePayload({
        schemaVersion: 1,
        manifestVersion: "2026.12.13.2",
        commonProbeModels: {
          "OpenAI (GPT)": ["gpt-hot-probe", "gpt-6.3-astra"],
          claude: ["claude-hot-probe", "claude-sonnet-4-6[1m]"],
          mimo: ["mimo-v2", "deepseek-hot"],
        },
      }),
    );

    const groups = getCommonProbeModelGroups();
    const gpt = groups.find((group) => group.vendor === "gpt");
    expect(gpt?.models).toContain("gpt-hot-probe");
    expect(
      gpt?.models.filter((model) => model === "gpt-6.3-astra"),
    ).toHaveLength(1);

    const claude = groups.find((group) => group.vendor === "claude");
    expect(claude?.models).toContain("claude-hot-probe");
    expect(claude?.models).toContain("claude-sonnet-4-6");
    expect(
      claude?.models.filter((model) => model === "claude-sonnet-4-6"),
    ).toHaveLength(1);

    // 未命中已知组名时按模型名归类
    const deepseek = groups.find((group) => group.vendor === "deepseek");
    expect(deepseek?.models).toContain("deepseek-hot");

    // 仍无法归类的模型保留独立厂商分组
    const mimo = groups.find((group) => group.label === "mimo");
    expect(mimo).toMatchObject({ models: ["mimo-v2"] });
    expect(mimo?.vendor).toBe("remote:mimo");

    const allModels = groups.flatMap((group) => group.models);
    expect(allModels).toHaveLength(new Set(allModels).size);
  });
});

describe("codex preset model metadata", () => {
  it("is reference-stable without changes and recomputes after hot update", () => {
    const initial = codexPresetModelSources();
    expect(codexPresetModelSources()).toBe(initial);

    const target = codexProviderPresets.find(
      (preset) => preset.name === "GitHub Copilot",
    );
    expect(target).toBeDefined();
    const hotPreset = {
      ...target!,
      modelCatalog: [
        ...(target!.modelCatalog ?? []),
        { model: "gpt-hot-meta", contextWindow: 123456 },
      ],
    };

    setRemotePresetsPayload(
      makePayload({
        schemaVersion: 1,
        manifestVersion: "2026.12.13.2",
        codex: { upsert: [hotPreset] },
      }),
    );

    const updated = codexPresetModelSources();
    expect(updated).not.toBe(initial);
    expect(
      updated.some(
        (source) => source.models.get("gpt-hot-meta")?.contextWindow === 123456,
      ),
    ).toBe(true);

    resetRemotePresetsStore();
    const restored = codexPresetModelSources();
    expect(restored).not.toBe(updated);
    expect(restored.some((source) => source.models.has("gpt-hot-meta"))).toBe(
      false,
    );
    expect(codexPresetModelSources()).toBe(restored);
  });
});

describe("resolvePresetById", () => {
  const presets = [{ name: "Alpha" }, { name: "Beta" }];

  it("resolves stable name keys and legacy index formats", () => {
    expect(resolvePresetById("claude", presets, "claude:Alpha")).toBe(
      presets[0],
    );
    expect(resolvePresetById("claude", presets, "claude-1")).toBe(presets[1]);
    expect(
      resolvePresetById("claude-desktop", presets, "claude-desktop-0"),
    ).toBe(presets[0]);
    expect(resolvePresetById("claude", presets, "claude:Missing")).toBe(
      undefined,
    );
    expect(resolvePresetById("claude", presets, "codex-1")).toBe(undefined);
    expect(resolvePresetById("claude", presets, null)).toBe(undefined);
  });
});
