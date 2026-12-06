import { act, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UpdateProvider, useUpdate } from "@/contexts/UpdateContext";

const mocks = vi.hoisted(() => ({
  status: {
    supported: true,
    enabled: false,
    downloading: false,
    ready: null as { version: string } | null,
    routingInUse: false,
  },
  checkForUpdate: vi.fn(),
  downloadAppUpdate: vi.fn(),
}));

const eventMocks = vi.hoisted(() => {
  const handlers = new Map<
    string,
    Set<(event: { payload: unknown }) => void>
  >();
  return {
    handlers,
    listen: vi.fn(
      async (name: string, handler: (event: { payload: unknown }) => void) => {
        let set = handlers.get(name);
        if (!set) {
          set = new Set();
          handlers.set(name, set);
        }
        set.add(handler);
        return () => set.delete(handler);
      },
    ),
    emit: (name: string, payload: unknown) => {
      handlers.get(name)?.forEach((handler) => handler({ payload }));
    },
    clear: () => handlers.clear(),
  };
});

vi.mock("@tauri-apps/api/event", () => ({
  listen: eventMocks.listen,
}));

vi.mock("@/lib/api/settings", () => ({
  settingsApi: {
    // 每次返回新对象，和真实 IPC 一样
    getAutoUpdateStatus: vi.fn(async () => ({
      ...mocks.status,
      ready: mocks.status.ready ? { ...mocks.status.ready } : null,
    })),
    downloadAppUpdate: mocks.downloadAppUpdate,
  },
}));

vi.mock("@/lib/updater", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/updater")>()),
  checkForUpdate: mocks.checkForUpdate,
}));

let ctx: ReturnType<typeof useUpdate>;
function Probe() {
  ctx = useUpdate();
  return (
    <div data-testid="probe">
      {String(ctx.hasUpdate)}:{ctx.updateInfo?.availableVersion ?? "-"}
    </div>
  );
}

describe("UpdateProvider auto update", () => {
  beforeEach(() => {
    vi.useRealTimers();
    mocks.status.ready = null;
    mocks.status.enabled = false;
    mocks.status.downloading = false;
    mocks.checkForUpdate.mockReset();
    mocks.downloadAppUpdate.mockReset();
    mocks.downloadAppUpdate.mockResolvedValue(null);
    eventMocks.clear();
  });

  afterEach(() => {
    vi.unstubAllEnvs();
  });

  const available = (version: string) => ({
    status: "available",
    info: { currentVersion: "4.0.0", availableVersion: version },
  });

  it("starts the background download as soon as the startup check finds a new version", async () => {
    // 开发构建不主动下载，这里按正式构建测
    vi.stubEnv("DEV", false);
    mocks.status.enabled = true;
    mocks.checkForUpdate.mockResolvedValue(available("4.1.0"));

    render(
      <UpdateProvider>
        <Probe />
      </UpdateProvider>,
    );

    // 启动检查在挂载 1 秒后才跑
    await waitFor(
      () => expect(mocks.downloadAppUpdate).toHaveBeenCalledTimes(1),
      { timeout: 3000 },
    );
    // 再查一次同一版本不会重复触发下载
    await act(async () => {
      await ctx.checkUpdate();
      await ctx.refreshAutoUpdate();
    });
    expect(mocks.downloadAppUpdate).toHaveBeenCalledTimes(1);
  });

  it("does not download when the toggle is off", async () => {
    mocks.checkForUpdate.mockResolvedValue(available("4.1.0"));

    render(
      <UpdateProvider>
        <Probe />
      </UpdateProvider>,
    );

    await waitFor(
      () => expect(screen.getByTestId("probe")).toHaveTextContent("true:4.1.0"),
      { timeout: 3000 },
    );
    expect(mocks.downloadAppUpdate).not.toHaveBeenCalled();
  });

  it("treats a downloaded package as an available update even when the online check fails", async () => {
    mocks.status.ready = { version: "4.1.0" };
    mocks.checkForUpdate.mockRejectedValue(new Error("offline"));

    render(
      <UpdateProvider>
        <Probe />
      </UpdateProvider>,
    );

    await waitFor(() =>
      expect(screen.getByTestId("probe")).toHaveTextContent("true:4.1.0"),
    );
  });

  it("rechecks online at most once per downloaded version while the prompt polls", async () => {
    mocks.status.ready = { version: "4.1.0" };
    mocks.checkForUpdate.mockRejectedValue(new Error("offline"));

    render(
      <UpdateProvider>
        <Probe />
      </UpdateProvider>,
    );
    await waitFor(() => expect(ctx.readyUpdate?.version).toBe("4.1.0"));
    // 启动检查（1 秒后）之外，补查只该发生一次
    await waitFor(() => expect(mocks.checkForUpdate).toHaveBeenCalled());
    const callsAfterFirstRecheck = mocks.checkForUpdate.mock.calls.length;

    for (let i = 0; i < 3; i += 1) {
      await act(async () => {
        await ctx.refreshAutoUpdate();
      });
    }
    expect(mocks.checkForUpdate.mock.calls.length).toBe(callsAfterFirstRecheck);
  });

  it("tracks download progress and clears it when the update is ready", async () => {
    render(
      <UpdateProvider>
        <Probe />
      </UpdateProvider>,
    );
    await waitFor(() => expect(eventMocks.listen).toHaveBeenCalled());

    act(() => {
      eventMocks.emit("update-download-progress", {
        version: "4.1.0",
        downloaded: 2048,
        total: 4096,
      });
    });
    expect(ctx.downloadProgress).toEqual({
      version: "4.1.0",
      downloaded: 2048,
      total: 4096,
    });
    expect(ctx.autoUpdateDownloading).toBe(false);

    // 后台下载状态刷新为 downloading 时，进度仍保留
    mocks.status.downloading = true;
    await act(async () => {
      await ctx.refreshAutoUpdate();
    });
    expect(ctx.autoUpdateDownloading).toBe(true);
    expect(ctx.downloadProgress?.downloaded).toBe(2048);

    // 后台下好（app-update-ready）：进度收起且有更新可装
    act(() => {
      eventMocks.emit("app-update-ready", { version: "4.1.0" });
    });
    expect(ctx.downloadProgress).toBeNull();
    expect(ctx.readyUpdate?.version).toBe("4.1.0");
    expect(ctx.autoUpdateDownloading).toBe(false);
  });

  it("clears download progress when an auto download ends or fails", async () => {
    mocks.status.enabled = true;
    // 后台开始下载时后端状态为 downloading
    mocks.status.downloading = true;
    render(
      <UpdateProvider>
        <Probe />
      </UpdateProvider>,
    );
    await waitFor(() => expect(ctx.autoUpdateDownloading).toBe(true));

    act(() => {
      eventMocks.emit("update-download-progress", {
        version: "4.1.0",
        downloaded: 1024,
        total: null,
      });
    });
    expect(ctx.downloadProgress).toEqual({
      version: "4.1.0",
      downloaded: 1024,
      total: null,
    });

    // 下载失败（后端调用返回错误、状态回到未下载）：手动 startAutoDownload 的 finally 清空进度
    mocks.status.downloading = false;
    mocks.downloadAppUpdate.mockRejectedValueOnce(new Error("network"));
    await act(async () => {
      await ctx.startAutoDownload();
    });
    expect(ctx.downloadProgress).toBeNull();
    expect(ctx.autoUpdateDownloading).toBe(false);
  });
});
