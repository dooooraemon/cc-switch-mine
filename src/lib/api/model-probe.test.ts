import { describe, it, expect, vi, beforeEach } from "vitest";
import { probeModelsForConfig } from "./model-probe";

const invoke = vi.hoisted(() => vi.fn().mockResolvedValue([]));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

describe("probeModelsForConfig", () => {
  beforeEach(() => {
    invoke.mockClear();
  });

  it("passes appType and impersonateClaudeCode through to the backend", async () => {
    await probeModelsForConfig({
      baseUrl: "https://example.com/v1",
      apiKey: "test-key",
      models: ["claude-sonnet-4"],
      appType: "codex",
      impersonateClaudeCode: true,
      apiFormat: "anthropic",
      isFullUrl: false,
      apiKeyField: "ANTHROPIC_API_KEY",
      customUserAgent: "custom-ua/1.0",
      requestHeaders: { "x-custom": "1" },
      concurrency: 2,
      timeoutSecs: 10,
    });

    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenLastCalledWith("probe_models_for_config", {
      baseUrl: "https://example.com/v1",
      apiKey: "test-key",
      models: ["claude-sonnet-4"],
      appType: "codex",
      impersonateClaudeCode: true,
      apiFormat: "anthropic",
      isFullUrl: false,
      apiKeyField: "ANTHROPIC_API_KEY",
      customUserAgent: "custom-ua/1.0",
      requestHeaders: { "x-custom": "1" },
      concurrency: 2,
      timeoutSecs: 10,
    });
  });

  it("leaves appType and impersonateClaudeCode undefined when omitted", async () => {
    await probeModelsForConfig({
      baseUrl: "https://example.com/v1",
      apiKey: "test-key",
      models: ["gpt-5"],
    });

    expect(invoke).toHaveBeenLastCalledWith("probe_models_for_config", {
      baseUrl: "https://example.com/v1",
      apiKey: "test-key",
      models: ["gpt-5"],
      appType: undefined,
      impersonateClaudeCode: undefined,
      apiFormat: undefined,
      isFullUrl: undefined,
      apiKeyField: undefined,
      customUserAgent: undefined,
      requestHeaders: undefined,
      concurrency: undefined,
      timeoutSecs: undefined,
    });
  });
});
