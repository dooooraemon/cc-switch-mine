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
});
