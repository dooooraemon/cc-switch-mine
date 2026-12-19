import { describe, expect, it } from "vitest";

import {
  fillAgyModel,
  fillCodexCatalogModel,
} from "@/components/providers/forms/modelMetadataFill";
import type { KnownModelMetadata } from "@/lib/modelMetadata";

const metadata: KnownModelMetadata = {
  contextWindow: 262144,
  maxOutputTokens: 32768,
  reasoning: true,
  reasoningEfforts: ["max", "low", "turbo", "high"],
  inputModalities: ["text", "image", "video"],
  outputModalities: ["text"],
  cost: { input: 1, output: 4 },
};

const CODEX_LEVELS = ["none", "low", "medium", "high", "xhigh", "max"];
const AGY_LEVELS = ["low", "medium", "high", "xhigh", "max"];

describe("fillCodexCatalogModel", () => {
  it("fills blank fields in Codex's level order", () => {
    expect(
      fillCodexCatalogModel(
        { model: "kimi-k2.6", contextWindow: "" },
        metadata,
        CODEX_LEVELS,
      ),
    ).toEqual({
      model: "kimi-k2.6",
      contextWindow: "262144",
      reasoningLevels: ["low", "high", "max"],
      inputModalities: ["text", "image"],
    });
  });

  it("never overwrites what the user already set", () => {
    const row = {
      model: "kimi-k2.6",
      contextWindow: "128000",
      reasoningLevels: ["high"],
      inputModalities: ["text"],
    };
    expect(fillCodexCatalogModel(row, metadata, CODEX_LEVELS)).toEqual(row);
  });

  it("never turns image input off for a text-only lookup", () => {
    expect(
      fillCodexCatalogModel(
        { model: "deepseek-v4.1-flash-1017", contextWindow: "" },
        { contextWindow: 1_000_000, inputModalities: ["text"] },
        CODEX_LEVELS,
      ),
    ).toEqual({
      model: "deepseek-v4.1-flash-1017",
      contextWindow: "1000000",
    });
  });

  it("keeps audio input so Codex sends audio attachments as audio", () => {
    expect(
      fillCodexCatalogModel(
        { model: "gpt-6.3-astra", contextWindow: "" },
        { inputModalities: ["text", "image", "audio", "video"] },
        CODEX_LEVELS,
      ),
    ).toEqual({
      model: "gpt-6.3-astra",
      contextWindow: "",
      inputModalities: ["text", "image", "audio"],
    });
  });
});

describe("fillAgyModel", () => {
  it("caps output tokens at half the context window and keeps existing values", () => {
    expect(
      fillAgyModel(
        { maxTokens: "", maxOutputTokens: "" },
        {
          contextWindow: 100000,
          maxOutputTokens: 80000,
          reasoningEfforts: ["minimal", "high", "none"],
          inputModalities: ["text", "image"],
        },
        AGY_LEVELS,
      ),
    ).toEqual({
      maxTokens: "100000",
      maxOutputTokens: "50000",
      effortVariants: ["high"],
      supportsImages: true,
    });
  });
});
