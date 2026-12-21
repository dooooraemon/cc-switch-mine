import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { GPT_CONTEXT_WINDOW_CAP } from "@/lib/modelMetadata";

describe("Claude Code provider presets", () => {
  it("keeps the built-in presets in order without Flexem copies", () => {
    expect(providerPresets.map((preset) => preset.name)).toEqual([
      "Claude Official",
      "GitHub Copilot",
      "Codex",
    ]);
    expect(
      providerPresets.some((preset) => preset.name.startsWith("Flexem")),
    ).toBe(false);
  });

  // 预设直接钉 Codex 订阅目录的 272K 窗口（与 GPT_CONTEXT_WINDOW_CAP 一致），不暴露表单输入框
  it("should pin the Codex-catalog 272K window without exposing form fields", () => {
    const codex = providerPresets.find((p) => p.name === "Codex");
    expect(codex).toBeDefined();
    const env = (codex!.settingsConfig as any).env;
    expect(env.CLAUDE_CODE_MAX_CONTEXT_TOKENS).toBe(
      String(GPT_CONTEXT_WINDOW_CAP),
    );
    expect(env.CLAUDE_CODE_AUTO_COMPACT_WINDOW).toBe(
      String(GPT_CONTEXT_WINDOW_CAP),
    );
    expect(codex!.templateValues).toBeUndefined();
  });

  it("omits ANTHROPIC_MODEL in built-in GitHub Copilot and Codex presets while keeping tier defaults", () => {
    const copilot = providerPresets.find((p) => p.name === "GitHub Copilot");
    const codex = providerPresets.find((p) => p.name === "Codex");
    expect(copilot).toBeDefined();
    expect(codex).toBeDefined();

    const copilotEnv = (copilot!.settingsConfig as any).env;
    expect(copilotEnv.ANTHROPIC_MODEL).toBeUndefined();
    expect(copilotEnv.ANTHROPIC_DEFAULT_HAIKU_MODEL).toBe("claude-haiku-4.5");
    expect(copilotEnv.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe("claude-sonnet-5");
    expect(copilotEnv.ANTHROPIC_DEFAULT_OPUS_MODEL).toBe("claude-sonnet-5");

    const codexEnv = (codex!.settingsConfig as any).env;
    expect(codexEnv.ANTHROPIC_MODEL).toBeUndefined();
    expect(codexEnv.ANTHROPIC_DEFAULT_HAIKU_MODEL).toBe("gpt-5.6-luna");
    expect(codexEnv.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe("gpt-5.6-sol");
    expect(codexEnv.ANTHROPIC_DEFAULT_OPUS_MODEL).toBe("gpt-5.6-sol");
  });
});
