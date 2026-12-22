import { describe, expect, it } from "vitest";
import {
  agyGatewayFromSettings,
  agyGatewayIssue,
  agyGatewayToSettings,
  agyModelIds,
  agyModelRowIssue,
  mergeAgyModelsFromLiveConfig,
  type AgyModelRow,
} from "@/components/providers/forms/AgyGatewayFields";
import { fillAgyModel } from "@/components/providers/forms/modelMetadataFill";

const LEVELS = ["low", "medium", "high", "xhigh", "max"] as const;

const row = (fields: Partial<AgyModelRow>): AgyModelRow => ({
  rowId: "r",
  id: "m",
  ...fields,
});

describe("Antigravity gateway draft", () => {
  it("reads the row's gateway with the default model first", () => {
    const draft = agyGatewayFromSettings({
      env: { GEMINI_API_KEY: "fixture" },
      gateway: {
        wireProtocol: "openai",
        models: ["a", "b", " ", 3],
        defaultModel: "b",
        caCertPath: "/ca.pem",
        customHeaders: { "x-team": "1", bad: 2 },
        routeHint: "kept",
      },
    });
    expect({ ...draft, models: agyModelIds(draft) }).toEqual({
      wireProtocol: "openai",
      upstreamApiFormat: "passthrough",
      models: ["b", "a"],
      headers: { "x-team": "1" },
      caCertPath: "/ca.pem",
      rest: { routeHint: "kept" },
    });
  });

  it("writes back the options and keeps keys the form does not edit", () => {
    expect(
      agyGatewayToSettings({
        wireProtocol: "openai",
        upstreamApiFormat: "openai_responses",
        models: [" b", "a ", "b", "", " "].map((id, index) => ({
          rowId: `r${index}`,
          id,
        })),
        headers: { " X-Team ": "1", "draft-header:1": "" },
        caCertPath: " /ca.pem ",
        rest: { routeHint: "kept" },
      }),
    ).toEqual({
      routeHint: "kept",
      wireProtocol: "openai",
      upstreamApiFormat: "openai_responses",
      models: ["b", "a"],
      defaultModel: "b",
      customHeaders: { "X-Team": "1" },
      caCertPath: "/ca.pem",
    });
  });

  it("round-trips per-model options and keeps their unknown keys", () => {
    const draft = agyGatewayFromSettings({
      gateway: {
        models: ["a", "b", "c"],
        modelOptions: {
          a: {
            displayName: "Model A",
            maxTokens: 200000,
            maxOutputTokens: 32000,
            supportsThinking: true,
            futureFlag: false,
          },
          c: { supportsThinking: true, supportsImages: true },
          gone: { displayName: "dropped with its model" },
        },
      },
    });
    // supportsThinking 表单不提供开关，和其他不认识的键一样原样保留
    expect(
      draft.models.map(
        ({
          id,
          displayName,
          maxTokens,
          maxOutputTokens,
          supportsImages,
          extra,
        }) => [
          id,
          displayName,
          maxTokens,
          maxOutputTokens,
          supportsImages,
          extra,
        ],
      ),
    ).toEqual([
      [
        "a",
        "Model A",
        "200000",
        "32000",
        undefined,
        { supportsThinking: true, futureFlag: false },
      ],
      ["b", undefined, undefined, undefined, undefined, undefined],
      ["c", undefined, undefined, undefined, true, { supportsThinking: true }],
    ]);
    expect(agyGatewayToSettings(draft)).toEqual({
      models: ["a", "b", "c"],
      defaultModel: "a",
      modelOptions: {
        a: {
          futureFlag: false,
          displayName: "Model A",
          maxTokens: 200000,
          maxOutputTokens: 32000,
          supportsThinking: true,
        },
        c: { supportsThinking: true, supportsImages: true },
      },
    });
  });

  it("round-trips effort variants in level order and drops unknown levels", () => {
    const draft = agyGatewayFromSettings({
      gateway: {
        models: ["m"],
        modelOptions: { m: { effortVariants: ["max", "ultra", "low"] } },
      },
    });
    expect(draft.models[0].effortVariants).toEqual(["low", "max"]);
    expect(draft.models[0].extra).toBeUndefined();
    expect(agyGatewayToSettings(draft)?.modelOptions).toEqual({
      m: { effortVariants: ["low", "max"] },
    });
    draft.models[0].effortVariants = [];
    expect(agyGatewayToSettings(draft)?.modelOptions).toBeUndefined();
  });

  it("keeps the default effort only while it is one of the chosen levels", () => {
    const draft = agyGatewayFromSettings({
      gateway: {
        models: ["m"],
        modelOptions: {
          m: { effortVariants: ["low", "high"], defaultEffort: "high" },
        },
      },
    });
    expect(draft.models[0].defaultEffort).toBe("high");
    expect(agyGatewayToSettings(draft)?.modelOptions).toEqual({
      m: { effortVariants: ["low", "high"], defaultEffort: "high" },
    });
    draft.models[0].effortVariants = ["low"];
    expect(agyGatewayToSettings(draft)?.modelOptions).toEqual({
      m: { effortVariants: ["low"] },
    });
  });

  it("leaves no gateway object when every option is the default", () => {
    const draft = agyGatewayFromSettings({ env: {} });
    expect(draft.wireProtocol).toBe("genai");
    expect(draft.upstreamApiFormat).toBe("passthrough");
    expect(agyGatewayToSettings(draft)).toBeUndefined();
  });

  it("merges models.list from liveConfig with replace semantics for extra fields", () => {
    const base = agyGatewayFromSettings({
      gateway: {
        wireProtocol: "openai",
        models: ["gemini-4-neon"],
        modelOptions: {
          "gemini-4-neon": {
            provider: "google",
            thinkingBudget: 16384,
            supportsThinking: true,
            supportsImages: true,
            effortVariants: ["low", "high"],
            defaultEffort: "high",
          },
        },
      },
    });
    const edited = JSON.stringify({
      models: {
        defaultModelId: "deepseek-flash",
        list: [
          {
            modelId: "gemini-4-neon",
            maxTokens: 1048576,
            maxOutputTokens: 65536,
            supportsThinking: false,
            provider: "google",
          },
          {
            modelId: "deepseek-flash",
            maxTokens: 1048576,
            maxOutputTokens: 393216,
            supportsThinking: true,
            thinkingBudget: 8192,
            supportsThoughtCirculation: true,
          },
        ],
      },
    });
    const merged = mergeAgyModelsFromLiveConfig(base, edited);
    expect(merged.models.map((m) => m.id)).toEqual([
      "deepseek-flash",
      "gemini-4-neon",
    ]);
    // 已有行的代理控制字段保留，但删掉的 thinkingBudget 与 supportsThinking: false 被清除。
    expect(merged.models[1]).toMatchObject({
      rowId: base.models[0].rowId,
      id: "gemini-4-neon",
      maxTokens: "1048576",
      maxOutputTokens: "65536",
      supportsImages: true,
      effortVariants: ["low", "high"],
      defaultEffort: "high",
      extra: { provider: "google" },
    });
    expect(merged.models[0].extra).toEqual({
      supportsThinking: true,
      thinkingBudget: 8192,
      supportsThoughtCirculation: true,
    });
    // 无效 JSON 或缺失 models.list 时原样返回同一引用。
    expect(mergeAgyModelsFromLiveConfig(base, "{bad")).toBe(base);
    expect(mergeAgyModelsFromLiveConfig(base, '{"gateway":{}}')).toBe(base);
  });

  it("preserves invalid and empty maxTokens/maxOutputTokens so limitInvalid blocks saving", () => {
    const base = agyGatewayFromSettings({
      gateway: { wireProtocol: "openai", models: [] },
    });
    const cases: Array<[unknown, string]> = [
      [0, "0"],
      [-100, "-100"],
      [12.5, "12.5"],
      ["not-a-number", "not-a-number"],
      ["", "invalid"],
      ["   ", "invalid"],
    ];
    for (const [raw, expectedText] of cases) {
      const json = JSON.stringify({
        models: {
          list: [
            { modelId: "gemini-4-neon", maxTokens: raw },
            {
              modelId: "gemini-4-carbon",
              maxTokens: 1048576,
              maxOutputTokens: raw,
            },
          ],
        },
      });
      const merged = mergeAgyModelsFromLiveConfig(base, json);
      expect(merged.models[0].maxTokens).toBe(expectedText);
      expect(agyModelRowIssue(merged.models[0])).toBe("limitInvalid");
      expect(merged.models[1].maxOutputTokens).toBe(expectedText);
      expect(agyModelRowIssue(merged.models[1])).toBe("limitInvalid");
      expect(agyGatewayIssue(merged)).toEqual({
        model: "gemini-4-neon",
        issue: "limitInvalid",
      });
    }
  });

  it("returns the original gateway reference when models are semantically unchanged", () => {
    const base = agyGatewayFromSettings({
      gateway: {
        wireProtocol: "openai",
        models: ["gemini-4-neon"],
        modelOptions: {
          "gemini-4-neon": {
            maxTokens: 1048576,
            maxOutputTokens: 65536,
            provider: "google",
            thinkingBudget: 16384,
            supportsThinking: true,
            nested: { a: 1, b: 2 },
            effortVariants: ["low", "high"],
            defaultEffort: "high",
          },
        },
      },
    });
    // 键顺序不同但语义一致，且包含无关键 userSettings。
    const sameSemantics = JSON.stringify({
      userSettings: { theme: "dark" },
      models: {
        defaultModelId: "gemini-4-neon",
        list: [
          {
            thinkingBudget: 16384,
            nested: { b: 2, a: 1 },
            supportsThinking: true,
            provider: "google",
            maxOutputTokens: 65536,
            maxTokens: 1048576,
            modelId: "gemini-4-neon",
          },
        ],
      },
    });
    expect(mergeAgyModelsFromLiveConfig(base, sameSemantics)).toBe(base);
  });

  it("restores proxy metadata from preservedRows after temporarily shortening modelId", () => {
    const base = agyGatewayFromSettings({
      gateway: {
        wireProtocol: "genai",
        models: ["gemini-4-neon"],
        modelOptions: {
          "gemini-4-neon": {
            provider: "google",
            supportsImages: true,
            effortVariants: ["low", "high"],
            defaultEffort: "high",
          },
        },
      },
    });
    const backup = new Map<string, AgyModelRow>([
      ["gemini-4-neon", base.models[0]],
    ]);

    const shortened = mergeAgyModelsFromLiveConfig(
      base,
      JSON.stringify({
        models: {
          list: [{ modelId: "gemini-4-neo", provider: "google" }],
        },
      }),
      backup,
    );
    expect(shortened.models[0].id).toBe("gemini-4-neo");
    expect(shortened.models[0].effortVariants).toBeUndefined();

    const restored = mergeAgyModelsFromLiveConfig(
      shortened,
      JSON.stringify({
        models: {
          list: [{ modelId: "gemini-4-neon", provider: "google" }],
        },
      }),
      backup,
    );
    expect(restored.models[0]).toMatchObject({
      rowId: base.models[0].rowId,
      id: "gemini-4-neon",
      supportsImages: true,
      effortVariants: ["low", "high"],
      defaultEffort: "high",
      extra: { provider: "google" },
    });
  });
});

describe("Antigravity model limits", () => {
  it("flags combinations agy rejects", () => {
    // agy 认得的模型族自带上下文，其余必须填，空行不报
    expect(agyModelRowIssue(row({ id: "gpt-5.5" }))).toBeNull();
    expect(agyModelRowIssue(row({ id: "anthropic/Claude-Sonnet" }))).toBeNull();
    expect(agyModelRowIssue(row({ id: "gemini-3.5-flash" }))).toBeNull();
    expect(agyModelRowIssue(row({ id: " " }))).toBeNull();
    expect(agyModelRowIssue(row({ id: "deepseek-flash" }))).toBe(
      "contextRequired",
    );
    expect(agyModelRowIssue(row({ maxTokens: "30000" }))).toBeNull();
    expect(
      agyModelRowIssue(row({ maxTokens: "64000", maxOutputTokens: "32000" })),
    ).toBeNull();
    expect(agyModelRowIssue(row({ maxOutputTokens: "32000" }))).toBe(
      "outputNeedsContext",
    );
    expect(
      agyModelRowIssue(row({ maxTokens: "48000", maxOutputTokens: "32000" })),
    ).toBe("contextTooSmall");
    expect(agyModelRowIssue(row({ maxTokens: "12k" }))).toBe("limitInvalid");
    expect(agyModelRowIssue(row({ maxTokens: "0" }))).toBe("limitInvalid");
  });

  it("reports the first listed model with a problem", () => {
    expect(
      agyGatewayIssue({
        ...agyGatewayFromSettings(undefined),
        models: [
          row({ rowId: "1", id: " ", maxOutputTokens: "1" }),
          row({ rowId: "2", id: "gpt-ok" }),
          row({ rowId: "3", id: "bad", maxOutputTokens: "8000" }),
        ],
      }),
    ).toEqual({ model: "bad", issue: "outputNeedsContext" });
  });

  it("fills limits from metadata and caps output at half the context", () => {
    expect(
      fillAgyModel(
        row({}),
        {
          contextWindow: 128000,
          maxOutputTokens: 128000,
          reasoning: true,
        },
        LEVELS,
      ),
    ).toEqual({
      rowId: "r",
      id: "m",
      maxTokens: "128000",
      maxOutputTokens: "64000",
    });
    // 用户填过的不动
    expect(
      fillAgyModel(
        row({ maxTokens: "400000", maxOutputTokens: "1000" }),
        {
          contextWindow: 200000,
          maxOutputTokens: 64000,
        },
        LEVELS,
      ),
    ).toMatchObject({ maxTokens: "400000", maxOutputTokens: "1000" });
  });

  it("fills thinking levels agy knows, in canonical order", () => {
    // Gemini 的 minimal agy 不认，丢掉
    expect(
      fillAgyModel(
        row({}),
        {
          reasoningEfforts: ["high", "minimal", "low", "medium"],
        },
        LEVELS,
      ).effortVariants,
    ).toEqual(["low", "medium", "high"]);
    // genai 用不到的 max 照存，后端发布时跳过
    expect(
      fillAgyModel(
        row({}),
        { reasoningEfforts: ["low", "high", "max"] },
        LEVELS,
      ).effortVariants,
    ).toEqual(["low", "high", "max"]);
    // 用户选过的不动；一个都对不上不写
    expect(
      fillAgyModel(
        row({ effortVariants: ["high"] }),
        {
          reasoningEfforts: ["low", "medium", "high"],
        },
        LEVELS,
      ).effortVariants,
    ).toEqual(["high"]);
    expect(
      fillAgyModel(row({}), { reasoningEfforts: ["none"] }, LEVELS),
    ).not.toHaveProperty("effortVariants");
  });

  it("turns image input on only when the metadata lists images (#10219)", () => {
    expect(
      fillAgyModel(row({}), { inputModalities: ["text", "image"] }, LEVELS)
        .supportsImages,
    ).toBe(true);
    expect(
      fillAgyModel(row({}), { inputModalities: ["text"] }, LEVELS),
    ).not.toHaveProperty("supportsImages");
    // 只往「支持」补，不替用户关掉
    expect(
      fillAgyModel(
        row({ supportsImages: true }),
        { inputModalities: ["text"] },
        LEVELS,
      ).supportsImages,
    ).toBe(true);
  });
});
