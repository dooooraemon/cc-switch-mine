import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import {
  getUsageProviderLabel,
  usageProviderTitle,
} from "@/components/usage/providerLabel";

const t = ((key: string, options?: Record<string, unknown>) =>
  options?.app ? `${key}:${options.app}` : key) as unknown as TFunction;

describe("getUsageProviderLabel", () => {
  it("translates session-log placeholder names with the full app name", () => {
    expect(getUsageProviderLabel("Claude (Session)", t)).toEqual({
      label: "usage.sessionProvider.label:Claude Code",
      shortLabel: "usage.sessionProvider.short",
      hint: "usage.sessionProvider.hint",
    });
    expect(getUsageProviderLabel("Codex (Session)", t).label).toBe(
      "usage.sessionProvider.label:Codex",
    );
    expect(getUsageProviderLabel("Antigravity (Session)", t).label).toBe(
      "usage.sessionProvider.label:Antigravity",
    );
  });

  it("translates every retained session placeholder name the backend can return", () => {
    // 后端 provider_name_coalesce 里的占位名，保留应用都必须在前端对照表中有映射
    const rust = readFileSync(
      resolve(__dirname, "../../src-tauri/src/services/usage_stats.rs"),
      "utf8",
    );
    const names = [...rust.matchAll(/THEN '([^']+ \(Session\))'/g)].map(
      (m) => m[1],
    );
    const retained = [
      "Claude (Session)",
      "Codex (Session)",
      "Antigravity (Session)",
      "Copilot CLI (Session)",
    ];
    for (const name of retained) {
      expect(names).toContain(name);
      expect(getUsageProviderLabel(name, t).shortLabel).toBe(
        "usage.sessionProvider.short",
      );
    }
  });

  it("keeps real provider names as-is", () => {
    expect(getUsageProviderLabel("DeepSeek", t)).toEqual({
      label: "DeepSeek",
      shortLabel: "DeepSeek",
    });
  });

  it("falls back to unknown provider for empty names", () => {
    expect(getUsageProviderLabel("", t).label).toBe("usage.unknownProvider");
    expect(getUsageProviderLabel(undefined, t).label).toBe(
      "usage.unknownProvider",
    );
  });

  it("appends the hint to the hover title only for placeholders", () => {
    expect(usageProviderTitle({ label: "A", hint: "B" })).toBe("A\nB");
    expect(usageProviderTitle({ label: "A" })).toBe("A");
  });
});
