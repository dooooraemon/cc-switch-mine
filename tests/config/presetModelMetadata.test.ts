import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { codexPresetModelSources } from "@/config/presetModelMetadata";
import { GPT_CONTEXT_WINDOW_CAP, isGptModelId } from "@/lib/modelMetadata";
import { resetRemotePresetsStore } from "@/lib/presetRegistry";
import { installRepoPresetManifest } from "../utils/presetManifestFixture";

describe("preset model metadata sources", () => {
  beforeEach(() => {
    installRepoPresetManifest();
  });

  afterEach(() => {
    resetRemotePresetsStore();
  });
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

  it("caps GPT windows at the subscription window except on API-billed hosts", () => {
    // 这条守卫约束的是「预设里手工核实的目录值」：中转多走 ChatGPT 订阅分发，按订阅
    // 窗口 272K 封顶；按 API 计费的网关（历史上 OpenRouter / Vercel / Cloudflare /
    // DigitalOcean，本次为公司网关 ag.fbox360.com）参考卡目录就是 OpenAI API 的
    // 1.05M，逐条按地址放行。运行时 `capGptContextWindow` 只作用于 models.dev 原厂
    // 兜底条目，不碰同地址预设的值，所以这里的豁免不改变运行时行为。
    const apiBilledHosts = new Set(["ag.fbox360.com"]);
    const gptModels = codexPresetModelSources().flatMap((source) => {
      let host: string;
      try {
        host = new URL(source.baseUrl).hostname;
      } catch {
        host = "";
      }
      return [...source.models]
        .filter(([id]) => isGptModelId(id))
        .filter(([, metadata]) => metadata.contextWindow !== undefined)
        .map(([id, metadata]) => ({
          host,
          id,
          window: metadata.contextWindow as number,
        }));
    });
    expect(gptModels.length).toBeGreaterThan(0);
    expect(
      gptModels
        .filter(
          ({ host, window }) =>
            window > GPT_CONTEXT_WINDOW_CAP && !apiBilledHosts.has(host),
        )
        .map(({ host, id }) => `${host}:${id}`),
    ).toEqual([]);
    // 例外地址确实在用（不然这条豁免就是空转）
    expect(
      gptModels.some(
        ({ host, window }) =>
          apiBilledHosts.has(host) && window > GPT_CONTEXT_WINDOW_CAP,
      ),
    ).toBe(true);
  });
});
