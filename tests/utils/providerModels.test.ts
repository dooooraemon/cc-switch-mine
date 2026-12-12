import { describe, expect, it } from "vitest";
import type { Provider } from "@/types";
import {
  extractProviderModels,
  supportsModelConnectivityTest,
} from "@/utils/providerModels";

function makeProvider(overrides: Partial<Provider> = {}): Provider {
  return {
    id: "p1",
    name: "Test Provider",
    settingsConfig: {},
    ...overrides,
  };
}

describe("supportsModelConnectivityTest", () => {
  it("returns false for official and managed OAuth providers", () => {
    expect(
      supportsModelConnectivityTest(
        "claude",
        makeProvider({ category: "official" }),
      ),
    ).toBe(false);

    expect(
      supportsModelConnectivityTest(
        "codex",
        makeProvider({
          meta: {
            authBinding: {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: "acc-1",
            },
          },
        }),
      ),
    ).toBe(false);

    expect(
      supportsModelConnectivityTest(
        "claude",
        makeProvider({
          meta: { providerType: "github_copilot" },
        }),
      ),
    ).toBe(false);
  });

  it("returns true for custom third-party providers in supported apps", () => {
    const custom = makeProvider({
      category: "third_party",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk-123",
        },
      },
    });
    expect(supportsModelConnectivityTest("claude", custom)).toBe(true);
    expect(supportsModelConnectivityTest("codex", custom)).toBe(true);
    expect(supportsModelConnectivityTest("claude-desktop", custom)).toBe(true);
    expect(supportsModelConnectivityTest("agy", custom)).toBe(true);
    expect(supportsModelConnectivityTest("copilot", custom)).toBe(false);
  });
});

describe("extractProviderModels", () => {
  it("extracts and deduplicates Claude stackModels and env models without [1m]", () => {
    const provider = makeProvider({
      meta: {
        stackModels: [
          { model: "gpt-6.2-astra", oneM: true },
          { model: "gpt-6.3-astra", oneM: true },
        ],
      },
      settingsConfig: {
        env: {
          ANTHROPIC_MODEL: "gpt-6.2-astra[1m]",
          CLAUDE_CODE_SUBAGENT_MODEL: "deepseek-flash[1m]",
        },
      },
    });
    expect(extractProviderModels("claude", provider)).toEqual([
      "gpt-6.2-astra",
      "gpt-6.3-astra",
      "deepseek-flash",
    ]);
  });

  it("extracts Codex modelCatalog and TOML model", () => {
    const provider = makeProvider({
      settingsConfig: {
        config: 'model = "gpt-6-astra"\n',
        modelCatalog: {
          models: [{ model: "gpt-6.2-astra" }, { model: "gpt-6.3-astra" }],
          autoReviewModel: "gpt-6.2-sol",
        },
      },
    });
    expect(extractProviderModels("codex", provider)).toEqual([
      "gpt-6.2-astra",
      "gpt-6.3-astra",
      "gpt-6-astra",
      "gpt-6.2-sol",
    ]);
  });

  it("extracts Claude Desktop route upstream models", () => {
    const provider = makeProvider({
      meta: {
        claudeDesktopModelRoutes: {
          "claude-opus-5": { model: "gpt-6.2-astra" },
          "claude-opus-5-r2": { model: "gpt-6.3-astra" },
        },
      },
    });
    expect(extractProviderModels("claude-desktop", provider)).toEqual([
      "gpt-6.2-astra",
      "gpt-6.3-astra",
    ]);
  });

  it("extracts Agy/Gemini model from env.GEMINI_MODEL", () => {
    const provider = makeProvider({
      settingsConfig: {
        env: { GEMINI_MODEL: "gemini-2.5-pro" },
      },
    });
    expect(extractProviderModels("agy", provider)).toEqual([
      "gemini-2.5-pro",
    ]);
  });
});
