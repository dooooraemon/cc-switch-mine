import { afterEach, describe, expect, it } from "vitest";
import i18n, { i18nReady, syncLanguageFromSettings } from "@/i18n";
import { syncDocumentLanguage } from "@/i18n/languages";

describe("document language", () => {
  afterEach(async () => {
    await i18nReady;
    localStorage.removeItem("language");
    await i18n.changeLanguage("zh");
  });

  it("sets the document language to zh-CN", async () => {
    await i18nReady;
    await i18n.changeLanguage("zh");
    expect(document.documentElement.lang).toBe("zh-CN");
  });

  it("keeps zh-CN when syncing from settings", async () => {
    await i18nReady;
    await syncLanguageFromSettings("en");
    expect(document.documentElement.lang).toBe("zh-CN");
  });

  it("syncs document language to zh-CN without i18n", () => {
    syncDocumentLanguage("zh");
    expect(document.documentElement.lang).toBe("zh-CN");

    syncDocumentLanguage("fr");
    syncDocumentLanguage(null);
    expect(document.documentElement.lang).toBe("zh-CN");
  });
});
