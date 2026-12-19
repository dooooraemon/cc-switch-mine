import { beforeEach, describe, expect, it, vi } from "vitest";

const warning = vi.fn();
const success = vi.fn();
const getModelsDevSyncConfig = vi.fn();
const saveModelsDevSyncConfig = vi.fn();

vi.mock("@/lib/toast", () => ({
  toast: { warning, success, error: vi.fn() },
}));
vi.mock("@/lib/api/usage", () => ({
  usageApi: { getModelsDevSyncConfig, saveModelsDevSyncConfig },
}));

async function load() {
  vi.resetModules();
  return import("@/lib/backgroundTaskNotice");
}

type Options = { action: { onClick: () => void }; description: string };
const lastOptions = () => warning.mock.calls.at(-1)?.[1] as Options;

describe("notifyBackgroundTaskFailed", () => {
  beforeEach(() => {
    warning.mockReset();
    success.mockReset();
    getModelsDevSyncConfig.mockReset();
    saveModelsDevSyncConfig.mockReset();
    localStorage.clear();
  });

  it("shows models.dev sync failure at most once per launch and simplifies network errors", async () => {
    const { notifyBackgroundTaskFailed } = await load();
    notifyBackgroundTaskFailed(
      "modelsDevSync",
      new Error("error sending request for url (https://models.dev/api.json)"),
    );
    notifyBackgroundTaskFailed("modelsDevSync", new Error("offline"));

    const { default: i18n } = await import("@/i18n");
    expect(warning.mock.calls.map((call) => call[0])).toEqual([
      i18n.t("backgroundTask.modelsDevSyncFailed.title"),
    ]);
    // 连接层失败的原文换成一句话
    expect(lastOptions().description).toContain(
      i18n.t("backgroundTask.networkError"),
    );
    expect(lastOptions().description).not.toContain("models.dev/api.json");
  });

  it("turns off models.dev auto sync from the notice", async () => {
    const config = {
      autoSyncEnabled: true,
      includeCommonModels: true,
      selectedModelKeys: ["a"],
      excludedCommonModelKeys: [],
      lastSyncAt: null,
      lastSyncError: null,
    };
    getModelsDevSyncConfig.mockResolvedValue({ config, configPath: "/x" });
    saveModelsDevSyncConfig.mockResolvedValue(undefined);

    const { notifyBackgroundTaskFailed } = await load();
    notifyBackgroundTaskFailed("modelsDevSync", "offline", {
      source: "modelinfo.dev",
    });
    expect(lastOptions().description).toContain("modelinfo.dev");
    lastOptions().action.onClick();

    await vi.waitFor(() => expect(success).toHaveBeenCalled());
    expect(saveModelsDevSyncConfig).toHaveBeenCalledWith({
      ...config,
      autoSyncEnabled: false,
    });
  });
});
