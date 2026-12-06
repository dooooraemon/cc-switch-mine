import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AboutSection } from "@/components/settings/AboutSection";

const update = vi.hoisted(() => ({
  hasUpdate: true,
  updateInfo: {
    currentVersion: "4.0.53",
    availableVersion: "4.1.0",
  } as { currentVersion: string; availableVersion: string } | null,
  isChecking: false,
  autoUpdateSupported: true,
  autoUpdateDownloading: false,
  readyUpdate: null as { version: string } | null,
  downloadProgress: null as {
    version?: string;
    downloaded: number;
    total?: number | null;
  } | null,
  checkUpdate: vi.fn(async () => true),
  clearDownloadProgress: vi.fn(),
  refreshAutoUpdate: vi.fn(async () => {}),
  startAutoDownload: vi.fn(async () => {}),
  resetDismiss: vi.fn(),
}));

const api = vi.hoisted(() => ({
  settingsApi: {
    installUpdateAndRestart: vi.fn(async () => true),
    checkUpdates: vi.fn(async () => {}),
    openExternal: vi.fn(async () => {}),
    openPortableUpdateDownload: vi.fn(async () => {}),
  },
  providersApi: {
    updateTrayMenu: vi.fn(async () => {}),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options ? `${key}:${Object.values(options).join(",")}` : key,
  }),
}));

vi.mock("@/contexts/UpdateContext", () => ({
  useUpdate: () => update,
}));

vi.mock("@/lib/api", () => api);

vi.mock("@/lib/toast", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@/lib/onboardingTour", () => ({
  startOnboardingTour: vi.fn(),
}));

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn(async () => "4.0.53"),
}));

function renderAbout() {
  return render(<AboutSection isPortable={false} />);
}

function progressBar() {
  return screen.queryByRole("progressbar");
}

describe("AboutSection update download progress", () => {
  beforeEach(() => {
    update.hasUpdate = true;
    update.updateInfo = {
      currentVersion: "4.0.53",
      availableVersion: "4.1.0",
    };
    update.isChecking = false;
    update.autoUpdateSupported = true;
    update.autoUpdateDownloading = false;
    update.readyUpdate = null;
    update.downloadProgress = null;
    update.checkUpdate.mockClear();
    update.clearDownloadProgress.mockClear();
    api.settingsApi.installUpdateAndRestart.mockReset();
    api.settingsApi.installUpdateAndRestart.mockResolvedValue(true);
    api.settingsApi.checkUpdates.mockReset();
    api.settingsApi.checkUpdates.mockResolvedValue(undefined);
  });

  it("shows a determinate bar with percent and downloaded/total while the manual download runs", async () => {
    let finishInstall: (value: boolean) => void = () => {};
    api.settingsApi.installUpdateAndRestart.mockReturnValueOnce(
      new Promise<boolean>((resolve) => {
        finishInstall = resolve;
      }),
    );

    const { rerender } = renderAbout();
    await userEvent.click(
      screen.getByRole("button", { name: /settings\.updateTo:4\.1\.0/ }),
    );

    // 点击后、首包到达前：不确定态 + 正在连接下载源
    expect(progressBar()).toBeInTheDocument();
    expect(
      screen.getByText("settings.connectingDownloadSource"),
    ).toBeInTheDocument();

    // 收到首包：确定态进度条，宽度 50%，文本 50% 与 1.0 MB / 2.0 MB
    update.downloadProgress = {
      version: "4.1.0",
      downloaded: 1048576,
      total: 2097152,
    };
    rerender(<AboutSection isPortable={false} />);

    expect(progressBar()).toHaveAttribute("aria-valuenow", "50");
    expect(screen.getByText("50%")).toBeInTheDocument();
    expect(
      screen.getByText("settings.downloadedOfTotal:1.0 MB,2.0 MB"),
    ).toBeInTheDocument();
    const fill = progressBar()!.querySelector(".bg-primary");
    expect(fill).not.toBeNull();
    expect(fill).toHaveStyle({ width: "50%" });
    expect(fill?.className).not.toContain("animate-pulse");

    // 安装命令返回：手动下载状态复位（安装成功进程会退出，这里只验证 UI 复位）
    update.downloadProgress = null;
    await act(async () => {
      finishInstall(true);
    });
    await waitFor(() =>
      expect(screen.queryByText("50%")).not.toBeInTheDocument(),
    );
    expect(update.clearDownloadProgress).toHaveBeenCalled();
  });

  it("falls back to an indeterminate bar with downloaded bytes when total is missing", () => {
    update.autoUpdateDownloading = true;
    update.downloadProgress = {
      version: "4.1.0",
      downloaded: 524288,
      total: null,
    };
    renderAbout();

    const bar = progressBar();
    expect(bar).toBeInTheDocument();
    expect(bar).not.toHaveAttribute("aria-valuenow");
    expect(
      screen.getByText("settings.downloadedBytes:512 KB"),
    ).toBeInTheDocument();
    const fill = bar!.querySelector(".bg-primary");
    expect(fill).not.toBeNull();
    expect(fill?.className).toContain("animate-pulse");
  });

  it("shows connecting text when no first chunk has arrived yet", () => {
    update.autoUpdateDownloading = true;
    update.downloadProgress = null;
    renderAbout();

    expect(progressBar()).toBeInTheDocument();
    expect(
      screen.getByText("settings.connectingDownloadSource"),
    ).toBeInTheDocument();
  });

  it("hides the progress bar once the update is ready", () => {
    update.autoUpdateDownloading = false;
    update.readyUpdate = { version: "4.1.0" };
    // 即使残留一条 100% 的进度，也不应再显示
    update.downloadProgress = {
      version: "4.1.0",
      downloaded: 2097152,
      total: 2097152,
    };
    render(<AboutSection isPortable={false} autoUpdateEnabled />);

    expect(progressBar()).not.toBeInTheDocument();
    expect(screen.getByText("autoUpdate.downloadedInline")).toBeInTheDocument();
  });

  it("does not fake a 0% bar when installing a cached package", async () => {
    update.readyUpdate = { version: "4.1.0" };
    api.settingsApi.installUpdateAndRestart.mockReturnValueOnce(
      new Promise<boolean>(() => {}),
    );

    renderAbout();
    await userEvent.click(
      screen.getByRole("button", { name: /settings\.updateTo:4\.1\.0/ }),
    );

    expect(progressBar()).not.toBeInTheDocument();
    expect(screen.getByText("settings.updating")).toBeInTheDocument();
  });

  it("resets the manual download state after a failure", async () => {
    api.settingsApi.installUpdateAndRestart.mockRejectedValueOnce(
      new Error("download failed"),
    );

    renderAbout();
    await userEvent.click(
      screen.getByRole("button", { name: /settings\.updateTo:4\.1\.0/ }),
    );

    await waitFor(() => expect(progressBar()).not.toBeInTheDocument());
    expect(update.clearDownloadProgress).toHaveBeenCalled();
    expect(
      screen.getByRole("button", { name: /settings\.updateTo:4\.1\.0/ }),
    ).toBeEnabled();
  });
});
