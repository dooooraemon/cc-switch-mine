import { afterEach, beforeEach, describe, expect, it } from "vitest";
import {
  mergeClaudeDesktopPresetDraft,
  mergeClaudePresetDraft,
  mergeCodexPresetDraft,
  mergeGeminiPresetDraft,
} from "@/components/providers/forms/helpers/applyPresetToDraft";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import {
  getEffectiveClaudeDesktopPresets,
  getEffectiveClaudePresets,
  getEffectiveCodexPresets,
  resetRemotePresetsStore,
} from "@/lib/presetRegistry";
import { installRepoPresetManifest } from "../utils/presetManifestFixture";

describe("applyPresetToDraft", () => {
  beforeEach(() => {
    installRepoPresetManifest();
  });

  afterEach(() => {
    resetRemotePresetsStore();
  });

  it("preserves Claude API key and card name when updating models & endpoint", () => {
    const flexemGpt = getEffectiveClaudePresets().find(
      (p) => p.name === "Flexem-GPT",
    )!;
    const next = mergeClaudePresetDraft(
      {
        name: "My Custom Flexem Card",
        websiteUrl: "https://old.example.com",
        icon: "old",
        iconColor: "#000000",
        settingsConfig: {
          env: {
            ANTHROPIC_AUTH_TOKEN: "sk-user-secret-key",
            ANTHROPIC_BASE_URL: "https://old.example.com/v1",
            ANTHROPIC_MODEL: "gpt-6-luna",
          },
        },
        apiFormat: "anthropic",
        apiKeyField: "ANTHROPIC_AUTH_TOKEN",
        isFullUrl: false,
        stackModels: [{ model: "gpt-6-luna" }],
        claudeReasoningEffort: "auto",
        claudeSubagentReasoningEffort: "",
      },
      flexemGpt,
      { models: true, endpoint: true, identity: false, name: false },
    );

    expect(next.name).toBe("My Custom Flexem Card");
    expect(next.websiteUrl).toBe("https://old.example.com");
    expect(
      (next.settingsConfig.env as Record<string, unknown>).ANTHROPIC_AUTH_TOKEN,
    ).toBe("sk-user-secret-key");
    expect(
      (next.settingsConfig.env as Record<string, unknown>).ANTHROPIC_BASE_URL,
    ).toBe("https://ag.fbox360.com/v1/codex/responses");
    expect(
      (next.settingsConfig.env as Record<string, unknown>).ANTHROPIC_MODEL,
    ).toBeUndefined();
    expect(next.apiFormat).toBe("openai_responses");
    expect(next.isFullUrl).toBe(true);
    expect(next.stackModels?.map((m) => m.model)).toContain("gpt-6.3-astra");
    expect(next.stackModels?.map((m) => m.model)).not.toContain(
      "gpt-6.2-astra",
    );
  });

  it("preserves Codex OPENAI_API_KEY and updates modelCatalog when models checked", () => {
    const flexemCodex = getEffectiveCodexPresets().find(
      (p) => p.name === "Flexem-GPT/Gemini/DS(codex)",
    )!;
    const next = mergeCodexPresetDraft(
      {
        name: "Company Codex",
        websiteUrl: "",
        icon: "",
        iconColor: "",
        auth: { OPENAI_API_KEY: "sk-codex-secret" },
        config:
          'model = "old-model"\n[model_providers.custom]\nbase_url = "https://old"\n',
        modelCatalog: [{ model: "old-model" }],
        apiFormat: "openai_chat",
        codexChatReasoning: {},
        promptCacheRouting: "disabled",
      },
      flexemCodex,
      { models: true, endpoint: false, identity: false, name: false },
    );

    expect(next.name).toBe("Company Codex");
    expect(next.auth.OPENAI_API_KEY).toBe("sk-codex-secret");
    expect(next.apiFormat).toBe("openai_chat");
    expect(next.modelCatalog.map((m) => m.model)).toContain("gpt-6.3-astra");
    expect(next.modelCatalog.map((m) => m.model)).not.toContain(
      "gpt-6.2-astra",
    );
    expect(next.config).toContain('model = "gpt-6-astra"');
    expect(next.config).toContain('base_url = "https://old"');
  });

  it("preserves Gemini GEMINI_API_KEY when updating endpoint & models", () => {
    const preset = geminiProviderPresets[geminiProviderPresets.length - 1]!;
    const next = mergeGeminiPresetDraft(
      {
        name: "My Gemini",
        websiteUrl: "",
        icon: "",
        iconColor: "",
        env: {
          GEMINI_API_KEY: "AIza-user-secret",
          GOOGLE_GEMINI_BASE_URL: "https://old-gemini.example.com",
        },
        config: {},
      },
      preset,
      { models: true, endpoint: true, identity: true, name: false },
    );

    expect(next.name).toBe("My Gemini");
    expect(next.env.GEMINI_API_KEY).toBe("AIza-user-secret");
  });

  it("updates Claude Desktop proxy routes without overwriting name when name=false", () => {
    const flexemDesktop = getEffectiveClaudeDesktopPresets().find(
      (p) => p.name === "Flexem-GPT",
    )!;
    const next = mergeClaudeDesktopPresetDraft(
      {
        name: "Desktop Work",
        websiteUrl: "https://old.example.com",
        icon: "",
        iconColor: "",
        baseUrl: "https://old.example.com",
        apiFormat: "anthropic",
        apiKeyField: "ANTHROPIC_AUTH_TOKEN",
        isFullUrl: false,
        mode: "direct",
        reasoningEffort: "auto",
        directRoutes: [],
        proxyRoutes: [],
      },
      flexemDesktop,
      { models: true, endpoint: true, identity: false, name: false },
    );

    expect(next.name).toBe("Desktop Work");
    expect(next.mode).toBe("proxy");
    expect(next.isFullUrl).toBe(true);
    expect(next.proxyRoutes.map((r) => r.model)).toContain("gpt-6.3-astra");
    expect(next.proxyRoutes.map((r) => r.model)).not.toContain("gpt-6.2-astra");
  });
});
