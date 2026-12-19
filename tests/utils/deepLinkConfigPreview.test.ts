import { describe, expect, it } from "vitest";
import {
  agyLinkModels,
  parseDeepLinkConfigPreview,
} from "@/utils/deepLinkConfigPreview";

import agyGemini4Models from "../config/agyGemini4Models.json";

const encodeBase64 = (value: string) =>
  btoa(String.fromCharCode(...new TextEncoder().encode(value)));

describe("parseDeepLinkConfigPreview", () => {
  it("also masks secrets in Codex TOML previews", () => {
    const preview = parseDeepLinkConfigPreview({
      app: "codex",
      config: encodeBase64(
        JSON.stringify({
          auth: { OPENAI_API_KEY: "secret-auth-key" },
          config: 'experimental_bearer_token = "secret-config-key"',
        }),
      ),
      configFormat: "json",
    });

    expect(preview?.type).toBe("codex");
    expect(preview?.tomlConfig).not.toContain("secret-config-key");
  });
});

it("previews agy wrapped and flat configs without unrelated native options", () => {
  for (const config of [
    {
      env: {
        GEMINI_API_KEY: "fixture",
        GEMINI_MODEL: "legacy",
        NODE_OPTIONS: "ignored",
      },
      config: { model: { name: "native" }, arbitrary: "ignored" },
    },
    {
      GEMINI_API_KEY: "fixture",
      GEMINI_MODEL: "native",
      NODE_OPTIONS: "ignored",
    },
  ]) {
    const preview = parseDeepLinkConfigPreview({
      app: "agy",
      config: encodeBase64(JSON.stringify(config)),
    });
    expect(preview?.type).toBe("agy");
    expect(preview?.model).toBe("native");
    expect(preview?.env).toEqual({ GEMINI_API_KEY: "fixture" });
    expect(JSON.stringify(preview)).not.toContain("ignored");
  }
});

it("lists the agy models a link imports with their thinking levels", () => {
  // 没带 config：Gemini 4 的档位由后端补，其他模型没有
  expect(agyLinkModels({ model: "gemini-4-argon" })).toEqual([
    { id: "gemini-4-argon", levels: ["low", "medium", "high"] },
  ]);
  expect(agyLinkModels({ model: "toString" })).toEqual([
    { id: "toString", levels: [] },
  ]);
  expect(agyLinkModels({})).toEqual([]);
  // 默认模型在最前、去重，链接写了的档位优先
  expect(
    agyLinkModels({
      model: "deepseek-v4",
      config: encodeBase64(
        JSON.stringify({
          gateway: {
            models: ["gemini-4-neon", "deepseek-v4"],
            modelOptions: {
              "gemini-4-neon": { effortVariants: ["low", "high"] },
              "deepseek-v4": {
                displayName: "DeepSeek V4",
                effortVariants: ["high", "max"],
              },
            },
          },
        }),
      ),
    }),
  ).toEqual([
    {
      id: "deepseek-v4",
      displayName: "DeepSeek V4",
      levels: ["high", "max"],
    },
    { id: "gemini-4-neon", levels: ["low", "high"] },
  ]);
});

it("previews Copilot providers.json entries and legacy env configs", () => {
  const preview = parseDeepLinkConfigPreview({
    app: "copilot",
    config: encodeBase64(
      JSON.stringify({
        provider: {
          type: "openai",
          baseUrl: "https://relay.example/v1",
          apiKey: "fixture",
          headers: { "X-Ignored": "ignored" },
        },
        models: [{ id: "m1" }, { id: "m2" }],
      }),
    ),
  });
  expect(preview).toEqual({
    type: "copilot",
    env: { baseUrl: "https://relay.example/v1", apiKey: "fixture" },
    model: "m1, m2",
  });

  const legacy = parseDeepLinkConfigPreview({
    app: "copilot",
    config: encodeBase64(
      JSON.stringify({
        env: {
          COPILOT_PROVIDER_BASE_URL: "https://relay.example/v1",
          COPILOT_PROVIDER_API_KEY: "fixture",
          COPILOT_MODEL: "m1",
        },
      }),
    ),
  });
  expect(legacy?.model).toBe("m1");
  expect(legacy?.env).toEqual({
    COPILOT_PROVIDER_API_KEY: "fixture",
    COPILOT_PROVIDER_BASE_URL: "https://relay.example/v1",
  });
});

it("shows the effective Copilot credential and ordered model IDs after overrides", () => {
  const config = encodeBase64(
    JSON.stringify({
      provider: {
        baseUrl: "https://example.org",
        bearerToken: "token",
        apiKey: "shadowed",
      },
      models: [{ id: "one" }, { id: "two" }],
    }),
  );
  expect(parseDeepLinkConfigPreview({ app: "copilot", config })?.env).toEqual({
    baseUrl: "https://example.org",
    bearerToken: "token",
  });
  expect(
    parseDeepLinkConfigPreview({
      app: "copilot",
      config,
      apiKey: "url-key",
      model: "two",
    }),
  ).toEqual({
    type: "copilot",
    env: { baseUrl: "https://example.org", apiKey: "url-key" },
    model: "two, one",
  });
});

it("keeps deep-link thinking levels aligned with the backend model fixture", () => {
  for (const [model, options] of Object.entries(agyGemini4Models)) {
    expect(agyLinkModels({ model })).toEqual([
      { id: model, levels: options.effortVariants },
    ]);
  }
});

it("keeps explicit Helium effort options ahead of defaults", () => {
  const config = encodeBase64(
    JSON.stringify({
      gateway: {
        models: ["gemini-helium"],
        modelOptions: { "gemini-helium": { effortVariants: ["xhigh"] } },
      },
    }),
  );
  expect(agyLinkModels({ config })).toEqual([
    { id: "gemini-helium", levels: ["xhigh"] },
  ]);
});
