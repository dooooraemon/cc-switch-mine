import { describe, expect, it } from "vitest";
import { parseDeepLinkConfigPreview } from "@/utils/deepLinkConfigPreview";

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
