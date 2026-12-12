import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { GPT_CONTEXT_WINDOW_CAP } from "@/lib/modelMetadata";

describe("Claude Code provider presets", () => {
  it("keeps the built-in presets in order", () => {
    expect(providerPresets.map((preset) => preset.name)).toEqual([
      "Claude Official",
      "GitHub Copilot",
      "Codex",
      "Flexem-Claude/Gemini/DS",
      "Flexem-GPT",
    ]);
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

  it("carries the Flexem model lists without sharing objects", () => {
    const claude = providerPresets.find(
      (p) => p.name === "Flexem-Claude/Gemini/DS",
    );
    const gpt = providerPresets.find((p) => p.name === "Flexem-GPT");
    expect(claude?.stackModels?.map((model) => model.model)).toEqual([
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
    expect(gpt?.stackModels?.map((model) => model.model)).toEqual([
      "gpt-6.2-astra",
      "gpt-6.2-sol",
      "gpt-6-luna",
      "gpt-6.3-astra",
    ]);
    // 两条预设各自调用工厂函数，列表数组与元素对象都不能共享。
    expect(claude?.stackModels).not.toBe(gpt?.stackModels);
    expect(claude?.stackModels?.[0]).not.toBe(gpt?.stackModels?.[0]);
    expect(claude?.stackModels?.[0]?.oneM).toBe(true);
    expect(claude?.stackModels?.[0]?.autoCompactWindow).toBe(850000);
  });
});
