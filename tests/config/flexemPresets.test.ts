import { describe, expect, it } from "vitest";
import { parse as parseToml } from "smol-toml";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { PRESET_SEARCH_ALIASES } from "@/config/presetSearchAliases";
import { PRESET_SORT_WEIGHTS } from "@/config/presetSortOrder";

// Flexem 两条通道在三个应用里的预设：地址、协议、模型清单、完整 URL 与子代理设置都要
// 对齐参考卡，且不携带任何密钥 / 用量脚本。

const CLAUDE_URL = "https://ag.fbox360.com/v1/code/completion";
const MULTI_URL = "https://ag.fbox360.com/v1/codex/responses";
const CODEX_MULTI_URL = "https://ag.fbox360.com/v1/codex";
const HOME_URL = "https://chat.fbox360.com/";

const CLAUDE_CODE_NAMES = ["Flexem-Claude/Gemini/DS", "Flexem-GPT"];
const CODEX_NAMES = ["Flexem-Claude", "Flexem-GPT/Gemini/DS(codex)"];
const DESKTOP_NAMES = [
  "Flexem-Claude",
  "Flexem-Claude/Gemini/DS",
  "Flexem-GPT",
];

const claudePreset = (name: string) => {
  const preset = providerPresets.find((item) => item.name === name);
  expect(preset, `Claude Code 预设「${name}」应存在`).toBeDefined();
  return preset!;
};

const codexPreset = (name: string) => {
  const preset = codexProviderPresets.find((item) => item.name === name);
  expect(preset, `Codex 预设「${name}」应存在`).toBeDefined();
  return preset!;
};

const desktopPreset = (name: string) => {
  const preset = claudeDesktopProviderPresets.find(
    (item) => item.name === name,
  );
  expect(preset, `Claude Desktop 预设「${name}」应存在`).toBeDefined();
  return preset!;
};

describe("Flexem presets - Claude Code", () => {
  it("Flexem-Claude/Gemini/DS points at the direct endpoint with 10 models", () => {
    const preset = claudePreset("Flexem-Claude/Gemini/DS");
    const env = (preset.settingsConfig as { env: Record<string, string> }).env;
    expect(env.ANTHROPIC_BASE_URL).toBe(CLAUDE_URL);
    expect(env.ANTHROPIC_AUTH_TOKEN).toBe("");
    expect(env.ANTHROPIC_MODEL).toBe("claude-opus-5-5[1m]");
    expect(env.CLAUDE_CODE_AUTO_COMPACT_WINDOW).toBe("1000000");
    expect(preset.category).toBe("third_party");
    expect(preset.apiFormat).toBeUndefined();
    expect(preset.isFullUrl).toBeUndefined();
    expect(preset.claudeSubagentReasoningEffort).toBeUndefined();
    expect(preset.stackModels?.map((model) => model.model)).toEqual([
      "claude-opus-5-5",
      "claude-fable-5-2",
      "claude-sonnet-5-5",
      "gemini-4-hydrogen",
      "gemini-4-neon",
      "gemini-4-carbon",
      "gemini-4-argon",
      "gemini-3.8-flash",
      "deepseek-flash",
      "deepseek-v4-pro",
    ]);
    for (const model of preset.stackModels ?? []) {
      expect(model.oneM).toBe(true);
      expect(model.autoCompactWindow).toBe(850000);
    }
  });

  it("Flexem-GPT uses the full Responses URL with only the GPT models", () => {
    const preset = claudePreset("Flexem-GPT");
    const env = (preset.settingsConfig as { env: Record<string, string> }).env;
    expect(env.ANTHROPIC_BASE_URL).toBe(MULTI_URL);
    expect(env.ANTHROPIC_AUTH_TOKEN).toBe("");
    expect(env.ANTHROPIC_MODEL).toBe("gpt-6.2-astra[1m]");
    expect(env.CLAUDE_CODE_SUBAGENT_MODEL).toBe("deepseek-flash[1m]");
    expect(env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE).toBe("1");
    expect(env.CLAUDE_CODE_FORK_SUBAGENT).toBeUndefined();
    expect(preset.category).toBe("third_party");
    expect(preset.apiFormat).toBe("openai_responses");
    expect(preset.isFullUrl).toBe(true);
    expect(preset.claudeSubagentReasoningEffort).toBe("max");
    const models = preset.stackModels?.map((model) => model.model);
    expect(models).toEqual([
      "gpt-6.2-astra",
      "gpt-6.2-sol",
      "gpt-6-luna",
      "gpt-6.3-astra",
    ]);
    for (const model of preset.stackModels ?? []) {
      expect(model.oneM).toBe(true);
      expect(model.autoCompactWindow).toBe(850000);
    }
  });

  it("keeps the two Claude Code cards free of duplicate models", () => {
    const direct = claudePreset("Flexem-Claude/Gemini/DS").stackModels ?? [];
    const route = claudePreset("Flexem-GPT").stackModels ?? [];
    const routeModels = new Set(route.map((model) => model.model));
    for (const model of direct) {
      expect(routeModels.has(model.model)).toBe(false);
    }
    const allModels = [...direct, ...route].map((model) => model.model);
    expect(new Set(allModels).size).toBe(allModels.length);
    expect(allModels).toHaveLength(14);
  });

  it("keeps preset top level limited to env", () => {
    for (const name of CLAUDE_CODE_NAMES) {
      expect(Object.keys(claudePreset(name).settingsConfig as object)).toEqual([
        "env",
      ]);
    }
  });
});

describe("Flexem presets - Codex", () => {
  it("Flexem-Claude routes Responses through the Anthropic endpoint", () => {
    const preset = codexPreset("Flexem-Claude");
    expect(preset.websiteUrl).toBe(HOME_URL);
    expect(preset.apiKeyUrl).toBe(HOME_URL);
    expect(preset.category).toBe("third_party");
    expect(preset.apiFormat).toBe("anthropic");
    expect(preset.auth).toEqual({ OPENAI_API_KEY: "" });
    const config = parseToml(preset.config) as {
      model: string;
      model_context_window: number;
      model_auto_compact_token_limit: number;
      model_providers: {
        custom: { base_url: string; wire_api: string; name: string };
      };
    };
    expect(config.model).toBe("claude-opus-5-5");
    expect(config.model_context_window).toBe(1000000);
    expect(config.model_auto_compact_token_limit).toBe(900000);
    expect(config.model_providers.custom.base_url).toBe(CLAUDE_URL);
    expect(config.model_providers.custom.wire_api).toBe("responses");
    expect(preset.modelCatalog?.map((model) => model.model)).toEqual([
      "claude-opus-5-5",
      "claude-fable-5-2",
      "claude-sonnet-5-5",
    ]);
  });

  it("Flexem-GPT/Gemini/DS(codex) connects to the Codex gateway directly", () => {
    const preset = codexPreset("Flexem-GPT/Gemini/DS(codex)");
    expect(preset.websiteUrl).toBe(HOME_URL);
    expect(preset.apiKeyUrl).toBe(HOME_URL);
    expect(preset.category).toBe("third_party");
    expect(preset.apiFormat).toBe("openai_responses");
    expect(preset.auth).toEqual({ OPENAI_API_KEY: "" });
    const config = parseToml(preset.config) as {
      model: string;
      model_reasoning_effort: string;
      model_providers: { custom: { base_url: string; wire_api: string } };
    };
    expect(config.model).toBe("gpt-6-astra");
    expect(config.model_reasoning_effort).toBe("ultra");
    expect(config.model_providers.custom.base_url).toBe(CODEX_MULTI_URL);
    expect(config.model_providers.custom.wire_api).toBe("responses");
    expect(preset.modelCatalog?.map((model) => model.model)).toEqual([
      "gpt-6.2-astra",
      "gpt-6.2-sol",
      "gpt-6-luna",
      "gemini-4-hydrogen",
      "gemini-4-neon",
      "gemini-4-carbon",
      "gemini-4-argon",
      "gemini-3.8-flash",
      "deepseek-flash",
      "deepseek-v4-pro",
      "gpt-6.3-astra",
    ]);
    // 各档思考能力与默认档照参考卡：GPT / DeepSeek 默认 max，Gemini 不带默认档。
    const catalog = preset.modelCatalog ?? [];
    expect(catalog[0].reasoningLevels).toEqual([
      "low",
      "medium",
      "high",
      "xhigh",
      "max",
      "ultra",
    ]);
    expect(catalog[0].defaultReasoningLevel).toBe("max");
    expect(catalog[3].reasoningLevels).toEqual([
      "low",
      "medium",
      "high",
      "xhigh",
    ]);
    expect(catalog[4].defaultReasoningLevel).toBeUndefined();
    expect(catalog[6].reasoningLevels).toEqual(["low", "medium", "high"]);
    expect(catalog[7].reasoningLevels).toEqual(["low", "medium", "high"]);
    expect(catalog[8].reasoningLevels).toEqual(["none", "low", "high", "max"]);
    expect(catalog[8].defaultReasoningLevel).toBe("max");
    expect(catalog[9].reasoningLevels).toEqual(["none", "low", "high", "max"]);
  });

  it("carries no usage script and no shared credentials", () => {
    for (const name of ["Flexem-Claude", "Flexem-GPT/Gemini/DS(codex)"]) {
      const preset = codexPreset(name);
      expect(
        (preset as { usage_script?: unknown }).usage_script,
      ).toBeUndefined();
      expect(preset.auth.OPENAI_API_KEY).toBe("");
    }
  });
});

describe("Flexem presets - Claude Desktop", () => {
  it("exposes exactly the three Flexem desktop presets", () => {
    expect(
      claudeDesktopProviderPresets
        .map((preset) => preset.name)
        .filter((name) => name.startsWith("Flexem")),
    ).toEqual(DESKTOP_NAMES);
  });

  it("Flexem-Claude connects directly with three same-name routes", () => {
    const preset = desktopPreset("Flexem-Claude");
    expect(preset.websiteUrl).toBe(HOME_URL);
    expect(preset.apiKeyUrl).toBe(HOME_URL);
    expect(preset.category).toBe("third_party");
    expect(preset.baseUrl).toBe(CLAUDE_URL);
    expect(preset.mode).toBe("direct");
    expect(preset.apiFormat).toBe("anthropic");
    expect(preset.isFullUrl).toBeUndefined();
    expect(
      preset.modelRoutes?.map((route) => [route.routeId, route.upstreamModel]),
    ).toEqual([
      ["claude-opus-5-5", "claude-opus-5-5"],
      ["claude-fable-5-2", "claude-fable-5-2"],
      ["claude-sonnet-5-5", "claude-sonnet-5-5"],
    ]);
    for (const route of preset.modelRoutes ?? []) {
      expect(route.supports1m).toBe(true);
    }
  });

  it("Flexem-Claude/Gemini/DS routes the same ten models as the local card", () => {
    const preset = desktopPreset("Flexem-Claude/Gemini/DS");
    expect(preset.websiteUrl).toBe(HOME_URL);
    expect(preset.apiKeyUrl).toBe(HOME_URL);
    expect(preset.category).toBe("third_party");
    expect(preset.baseUrl).toBe(CLAUDE_URL);
    expect(preset.mode).toBe("proxy");
    expect(preset.apiFormat).toBe("anthropic");
    expect(preset.isFullUrl).toBeUndefined();
    expect(preset.apiKeyField).toBeUndefined();
    expect(preset.modelRoutes).toEqual([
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
    ]);
    expect(preset.modelRoutes).toHaveLength(10);
  });

  it("Flexem-GPT uses the proxy mode and the full Responses URL", () => {
    const preset = desktopPreset("Flexem-GPT");
    expect(preset.websiteUrl).toBe(HOME_URL);
    expect(preset.apiKeyUrl).toBe(HOME_URL);
    expect(preset.category).toBe("third_party");
    expect(preset.baseUrl).toBe(MULTI_URL);
    expect(preset.mode).toBe("proxy");
    expect(preset.apiFormat).toBe("openai_responses");
    expect(preset.isFullUrl).toBe(true);
    expect(
      preset.modelRoutes?.map((route) => [route.routeId, route.upstreamModel]),
    ).toEqual([
      ["claude-opus-5", "gpt-6.2-astra"],
      ["claude-fable-5", "gpt-6.2-sol"],
      ["claude-sonnet-5", "gpt-6.2-sol"],
      ["claude-haiku-4-5", "gpt-6-luna"],
      ["claude-opus-5-r2", "gpt-6.3-astra"],
    ]);
    for (const route of preset.modelRoutes ?? []) {
      expect(route.supports1m).toBe(true);
    }
  });
});

describe("Flexem presets - links, search and sort", () => {
  const FLEXEM_NAMES = Array.from(
    new Set([...CLAUDE_CODE_NAMES, ...CODEX_NAMES, ...DESKTOP_NAMES]),
  );

  it("points every Flexem preset at the new homepage and API key page", () => {
    for (const preset of [
      ...CLAUDE_CODE_NAMES.map(claudePreset),
      ...CODEX_NAMES.map(codexPreset),
      ...DESKTOP_NAMES.map(desktopPreset),
    ]) {
      expect(preset.websiteUrl).toBe(HOME_URL);
      expect(preset.apiKeyUrl).toBe(HOME_URL);
    }
  });

  it("is searchable by flexem, Chinese name, pinyin and gateway host", () => {
    for (const name of FLEXEM_NAMES) {
      expect(PRESET_SEARCH_ALIASES[name]).toContain("flexem");
      expect(PRESET_SEARCH_ALIASES[name]).toContain("繁易");
      expect(PRESET_SEARCH_ALIASES[name]).toContain("fanyi");
      expect(PRESET_SEARCH_ALIASES[name]).toContain("fbox360");
    }
    expect(PRESET_SEARCH_ALIASES["Flexem-Claude/Gemini/DS"]).toContain(
      "gemini",
    );
    expect(PRESET_SEARCH_ALIASES["Flexem-Claude/Gemini/DS"]).toContain(
      "deepseek",
    );
    expect(PRESET_SEARCH_ALIASES["Flexem-GPT"]).toContain("gpt");
    expect(PRESET_SEARCH_ALIASES["Flexem-GPT/Gemini/DS(codex)"]).toContain(
      "codex",
    );
  });

  it("is weighted to the front of its category", () => {
    for (const name of FLEXEM_NAMES) {
      expect(PRESET_SORT_WEIGHTS[name]).toBe(-10);
    }
  });
});
