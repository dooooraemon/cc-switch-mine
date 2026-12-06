import { renderHook, act, waitFor } from "@testing-library/react";
import { useLayoutEffect } from "react";
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import i18n from "i18next";
import { useSettingsForm } from "@/hooks/useSettingsForm";

const useSettingsQueryMock = vi.fn();

vi.mock("@/lib/query", () => ({
  useSettingsQuery: (...args: unknown[]) => useSettingsQueryMock(...args),
}));

let changeLanguageSpy: ReturnType<typeof vi.spyOn<any, any>>;

beforeEach(() => {
  useSettingsQueryMock.mockReset();
  window.localStorage.clear();
  (i18n as any).language = "zh";
  changeLanguageSpy = vi
    .spyOn(i18n, "changeLanguage")
    .mockImplementation(async (lang?: string) => {
      (i18n as any).language = lang;
      return i18n.t;
    });
});

afterEach(() => {
  changeLanguageSpy.mockRestore();
});

describe("useSettingsForm Hook", () => {
  it("always defaults persisted language to zh", () => {
    useSettingsQueryMock.mockReturnValue({ data: null, isLoading: false });
    window.localStorage.setItem("language", "en");
    const { result } = renderHook(() => useSettingsForm());
    expect(result.current.readPersistedLanguage()).toBe("zh");
  });

  it("renders normalized cached settings on the first commit", () => {
    useSettingsQueryMock.mockReturnValue({
      data: {
        showInTray: undefined,
        minimizeToTrayOnClose: undefined,
        enableClaudePluginIntegration: undefined,
        claudeConfigDir: "  /Users/demo  ",
        codexConfigDir: "   ",
        language: "en",
      },
      isLoading: false,
    });

    const onCommit = vi.fn();
    renderHook(() => {
      const { settings, initialLanguage } = useSettingsForm();
      useLayoutEffect(() => {
        onCommit(settings, initialLanguage);
      }, [settings, initialLanguage]);
    });

    expect(onCommit).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({
        showInTray: true,
        minimizeToTrayOnClose: true,
        enableClaudePluginIntegration: false,
        claudeConfigDir: "/Users/demo",
        codexConfigDir: undefined,
        language: "zh",
      }),
      "zh",
    );
  });

  it("waits for the query when the settings cache is empty", () => {
    useSettingsQueryMock.mockReturnValue({ data: undefined, isLoading: true });
    const { result, rerender } = renderHook(() => useSettingsForm());
    expect(result.current.isLoading).toBe(true);
    expect(result.current.settings).toBeNull();

    useSettingsQueryMock.mockReturnValue({
      data: { showInTray: false, language: "zh" },
      isLoading: false,
    });
    rerender();
    expect(result.current.isLoading).toBe(false);
    expect(result.current.settings).toMatchObject({
      showInTray: false,
      language: "zh",
    });
  });

  it("normalizes non-zh server language settings to zh", async () => {
    useSettingsQueryMock.mockReturnValue({
      data: { language: "ja" },
      isLoading: false,
    });
    const { result } = renderHook(() => useSettingsForm());
    await waitFor(() => expect(result.current.settings?.language).toBe("zh"));
    expect(result.current.initialLanguage).toBe("zh");
  });

  it("updates fields in updateSettings", () => {
    useSettingsQueryMock.mockReturnValue({
      data: null,
      isLoading: false,
    });

    const { result } = renderHook(() => useSettingsForm());

    act(() => {
      result.current.updateSettings({ showInTray: false });
    });

    expect(result.current.settings?.showInTray).toBe(false);

    act(() => {
      result.current.updateSettings({ language: "zh" });
    });

    expect(result.current.settings?.language).toBe("zh");
  });

  it("should reset with server data and keep zh in resetSettings", async () => {
    useSettingsQueryMock.mockReturnValue({
      data: {
        showInTray: true,
        minimizeToTrayOnClose: true,
        enableClaudePluginIntegration: false,
        claudeConfigDir: "/origin",
        codexConfigDir: null,
        language: "zh",
      },
      isLoading: false,
    });

    const { result } = renderHook(() => useSettingsForm());

    await waitFor(() => {
      expect(result.current.settings).not.toBeNull();
    });

    changeLanguageSpy.mockClear();

    act(() => {
      result.current.resetSettings({
        showInTray: false,
        minimizeToTrayOnClose: false,
        enableClaudePluginIntegration: true,
        claudeConfigDir: "  /reset  ",
        codexConfigDir: "   ",
        agyConfigDir: "  /agy-reset  ",
        language: "zh",
      });
    });

    const settings = result.current.settings!;
    expect(settings.showInTray).toBe(false);
    expect(settings.minimizeToTrayOnClose).toBe(false);
    expect(settings.enableClaudePluginIntegration).toBe(true);
    expect(settings.claudeConfigDir).toBe("/reset");
    expect(settings.codexConfigDir).toBeUndefined();
    expect(settings.agyConfigDir).toBe("/agy-reset");
    expect(settings.language).toBe("zh");
    expect(result.current.initialLanguage).toBe("zh");
  });

  it("should not call changeLanguage repeatedly when language is consistent in syncLanguage", async () => {
    useSettingsQueryMock.mockReturnValue({
      data: {
        showInTray: true,
        minimizeToTrayOnClose: true,
        enableClaudePluginIntegration: false,
        claudeConfigDir: null,
        codexConfigDir: null,
        language: "zh",
      },
      isLoading: false,
    });

    const { result } = renderHook(() => useSettingsForm());

    await waitFor(() => {
      expect(result.current.settings).not.toBeNull();
    });

    changeLanguageSpy.mockClear();
    (i18n as any).language = "zh";

    act(() => {
      result.current.syncLanguage("zh");
    });

    expect(changeLanguageSpy).not.toHaveBeenCalled();
  });
});
