import { describe, expect, it } from "vitest";

import { codexPresetModelSources } from "@/config/presetModelMetadata";
import { GPT_CONTEXT_WINDOW_CAP, isGptModelId } from "@/lib/modelMetadata";

describe("preset model metadata sources", () => {
  it("collects reviewed model values from codex presets", () => {
    const list = codexPresetModelSources();
    expect(list.length).toBeGreaterThan(0);
    expect(codexPresetModelSources()).toBe(list);
    for (const source of list) {
      expect(source.baseUrl).toBeTruthy();
      expect(source.models.size).toBeGreaterThan(0);
    }
    const copilot = list.find(
      (source) => source.baseUrl === "https://api.githubcopilot.com",
    );
    expect(copilot?.models.get("gpt-6-astra")).toMatchObject({
      contextWindow: 272000,
      reasoningEfforts: ["low", "medium", "high", "xhigh", "max"],
    });
  });

  it("caps GPT windows at the subscription window", () => {
    const gptModels = codexPresetModelSources()
      .flatMap((source) => [...source.models])
      .filter(([id]) => isGptModelId(id));
    expect(gptModels.length).toBeGreaterThan(0);
    expect(
      gptModels.filter(
        ([, metadata]) =>
          metadata.contextWindow !== undefined &&
          metadata.contextWindow > GPT_CONTEXT_WINDOW_CAP,
      ),
    ).toEqual([]);
  });
});
