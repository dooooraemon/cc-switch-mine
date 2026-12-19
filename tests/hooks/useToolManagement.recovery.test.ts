import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ToolVersion } from "@/components/apps/useToolManagement";
import type { ToolInstallationReport } from "@/lib/api/settings";

const api = vi.hoisted(() => ({
  getToolVersions: vi.fn(),
  listToolInstallations: vi.fn(),
  probeToolInstallations: vi.fn(),
  runToolLifecycleAction: vi.fn(),
}));
vi.mock("@/lib/api", () => ({ settingsApi: api }));
vi.mock("@/lib/toast", () => ({
  toast: { info: vi.fn(), warning: vi.fn(), success: vi.fn(), error: vi.fn() },
}));

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

function version(name: string, found = true): ToolVersion {
  return {
    name,
    version: found ? "1.0.0" : null,
    latest_version: "1.0.0",
    error: found ? null : "not installed or not executable",
    installed_but_broken: false,
    env_type: "windows",
    wsl_distro: null,
    update_blocked_by_node: null,
  };
}

function installationReport(
  overrides: Partial<ToolInstallationReport> = {},
): ToolInstallationReport {
  return {
    tool: "copilot",
    installs: [
      {
        path: "E:/tools/copilot.exe",
        version: "1.0.0",
        runnable: true,
        error: null,
        source: "system",
        is_path_default: true,
      },
    ],
    is_conflict: false,
    needs_confirmation: false,
    command: "copilot update",
    anchored: true,
    unmanaged: false,
    ...overrides,
  };
}

async function mountTools() {
  const { useToolManagement } = await import(
    "@/components/apps/useToolManagement"
  );
  const view = renderHook(useToolManagement);
  await act(async () => {});
  return view;
}

async function advance(ms: number) {
  await act(async () => vi.advanceTimersByTimeAsync(ms));
}

describe("tool detection recovery", () => {
  let toolCount: number;

  beforeEach(async () => {
    vi.resetModules();
    const { TOOL_NAMES } = await import("@/components/apps/useToolManagement");
    toolCount = TOOL_NAMES.length;
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-10-16T12:00:00Z"));
    api.getToolVersions
      .mockReset()
      .mockImplementation(async (names: string[]) =>
        names.map((name) => version(name, name !== "copilot")),
      );
    api.listToolInstallations.mockReset().mockResolvedValue([]);
    api.probeToolInstallations.mockReset().mockResolvedValue([]);
    api.runToolLifecycleAction.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("retries once, then rechecks only the expired failure when focused", async () => {
    await mountTools();
    await advance(1999);
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount);
    await advance(1);
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 1);
    await advance(29_999);
    await act(async () => window.dispatchEvent(new Event("focus")));
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 1);
    await advance(1);
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 2);
    expect(api.getToolVersions).toHaveBeenLastCalledWith(["copilot"], {});
    await advance(60_000);
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 2);
  });

  it("cleans up its retry and focus listeners when the page unmounts", async () => {
    const view = await mountTools();
    view.unmount();
    await advance(31_000);
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount);
  });

  it("does not overlap an automatic or focus retry with a pending manual probe", async () => {
    const view = await mountTools();
    const pending = deferred<ToolVersion[]>();
    api.getToolVersions.mockImplementationOnce(() => pending.promise);
    let manual!: Promise<ToolVersion[]>;
    act(() => {
      manual = view.result.current.retryToolDetection("copilot");
    });
    await advance(31_000);
    await act(async () => window.dispatchEvent(new Event("focus")));
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 1);
    await act(async () => {
      pending.resolve([version("copilot")]);
      await manual;
    });
    expect(view.result.current.toolVersionByName.get("copilot")?.version).toBe(
      "1.0.0",
    );
  });

  it("defers the short retry while hidden and resumes it when visible", async () => {
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    await mountTools();
    await advance(5000);
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount);
    hidden.mockReturnValue(false);
    await act(async () =>
      document.dispatchEvent(new Event("visibilitychange")),
    );
    await advance(0);
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 1);
  });

  it("recovers failures cached by the startup background check", async () => {
    const { checkToolUpdatesInBackground } = await import(
      "@/components/apps/useToolManagement"
    );
    await checkToolUpdatesInBackground();
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount);
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) => version(name)),
    );
    const view = await mountTools();
    await advance(2000);
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 1);
    expect(api.getToolVersions).toHaveBeenLastCalledWith(["copilot"], {});
    expect(view.result.current.toolVersionByName.get("copilot")?.version).toBe(
      "1.0.0",
    );
  });

  it("does not extend healthy caches when a failed tool recovers", async () => {
    await mountTools();
    await advance(2000);
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) => version(name)),
    );
    await advance(31_000);
    await act(async () => window.dispatchEvent(new Event("focus")));
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 2);
    await advance(10 * 60_000 - 33_000);
    await act(async () => window.dispatchEvent(new Event("focus")));
    expect(api.getToolVersions).toHaveBeenCalledTimes(2 * toolCount + 2);
  });

  it("allows one new automatic retry after success ends a previous failure episode", async () => {
    const view = await mountTools();
    api.getToolVersions.mockResolvedValueOnce([version("copilot")]);
    await advance(2000);
    expect(view.result.current.toolVersionByName.get("copilot")?.version).toBe(
      "1.0.0",
    );
    api.getToolVersions.mockResolvedValueOnce([version("copilot", false)]);
    await act(async () => view.result.current.retryToolDetection("copilot"));
    api.getToolVersions.mockResolvedValueOnce([version("copilot")]);
    await advance(2000);
    expect(view.result.current.toolVersionByName.get("copilot")?.version).toBe(
      "1.0.0",
    );
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 3);
  });

  it("ignores a late failure after a newer probe has recovered the tool", async () => {
    const view = await mountTools();
    const oldProbe = deferred<ToolVersion[]>();
    api.getToolVersions.mockImplementationOnce(() => oldProbe.promise);
    let old!: Promise<ToolVersion[]>;
    act(() => {
      old = view.result.current.retryToolDetection("copilot");
    });
    api.getToolVersions.mockResolvedValueOnce([version("copilot")]);
    await act(async () => view.result.current.retryToolDetection("copilot"));
    await act(async () => {
      oldProbe.resolve([version("copilot", false)]);
      await old;
    });
    expect(view.result.current.toolVersionByName.get("copilot")?.version).toBe(
      "1.0.0",
    );
    await advance(2000);
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 2);
  });

  it("rechecks an expired failed tool while a different focus probe is pending", async () => {
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) =>
        version(name, name !== "copilot" && name !== "codex"),
      ),
    );
    const view = await mountTools();
    await advance(2000);
    const pendingPi = deferred<ToolVersion[]>();
    api.getToolVersions.mockImplementation((names: string[]) =>
      names[0] === "codex"
        ? pendingPi.promise
        : Promise.resolve(
            names.map((name) => version(name, name !== "copilot")),
          ),
    );
    await advance(30_000);
    await act(async () => window.dispatchEvent(new Event("focus")));
    const copilotCalls = () =>
      api.getToolVersions.mock.calls.filter(([names]) =>
        (names as string[]).includes("copilot"),
      ).length;
    const beforeRefocus = copilotCalls();
    await advance(31_000);
    await act(async () => window.dispatchEvent(new Event("focus")));
    const afterRefocus = copilotCalls();
    expect(view.result.current.isLoadingTools).toBe(true);
    await act(async () => pendingPi.resolve([version("codex")]));
    expect(afterRefocus).toBe(beforeRefocus + 1);
    expect(view.result.current.isLoadingTools).toBe(false);
  });

  it("allows a recovered tool to settle while another automatic retry is slow", async () => {
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) => version(name, name !== "agy" && name !== "copilot")),
    );
    const view = await mountTools();
    const pendingAgy = deferred<void>();
    api.getToolVersions.mockImplementation(async (names: string[]) => {
      const result: ToolVersion[] = [];
      for (const name of names) {
        if (name === "agy") await pendingAgy.promise;
        result.push(version(name));
      }
      return result;
    });
    await advance(2000);
    const copilotWhileAgyPending =
      view.result.current.toolVersionByName.get("copilot")?.version;
    await act(async () => pendingAgy.resolve());
    expect(copilotWhileAgyPending).toBe("1.0.0");
  });

  it("schedules recovery after a pending manual probe finishes on an unmounted page", async () => {
    const first = await mountTools();
    const pending = deferred<ToolVersion[]>();
    api.getToolVersions.mockImplementationOnce(() => pending.promise);
    let manual!: Promise<ToolVersion[]>;
    act(() => {
      manual = first.result.current.retryToolDetection("copilot");
    });
    first.unmount();
    const second = await mountTools();
    expect(api.getToolVersions).toHaveBeenCalledTimes(toolCount + 1);
    await act(async () => {
      pending.resolve([version("copilot", false)]);
      await manual;
    });
    api.getToolVersions.mockResolvedValueOnce([version("copilot")]);
    await advance(2000);
    expect(
      second.result.current.toolVersionByName.get("copilot")?.version,
    ).toBe("1.0.0");
  });

  it("keeps newer installation reports when earlier scans arrive late", async () => {
    const initialScan = deferred<ToolInstallationReport[]>();
    api.listToolInstallations.mockImplementationOnce(() => initialScan.promise);
    const view = await mountTools();
    const recovered = installationReport({ installs: [] });
    api.listToolInstallations.mockResolvedValueOnce([recovered]);
    api.getToolVersions.mockResolvedValueOnce([version("copilot")]);
    await advance(2000);
    expect(view.result.current.installReports?.copilot).toEqual(recovered);

    await act(async () =>
      initialScan.resolve([
        installationReport({ command: "", anchored: false }),
      ]),
    );
    expect(view.result.current.installReports?.copilot).toEqual(recovered);

    const freshDiagnostic = installationReport({
      is_conflict: true,
      needs_confirmation: true,
    });
    const slowRecovery = deferred<ToolInstallationReport[]>();
    api.getToolVersions.mockResolvedValueOnce([version("copilot", false)]);
    await act(async () => view.result.current.retryToolDetection("copilot"));
    api.listToolInstallations.mockImplementationOnce(
      () => slowRecovery.promise,
    );
    api.getToolVersions.mockResolvedValueOnce([version("copilot")]);
    await advance(2000);
    api.probeToolInstallations.mockResolvedValueOnce([freshDiagnostic]);
    await act(async () => view.result.current.handleDiagnoseAll());
    await act(async () => slowRecovery.resolve([installationReport()]));
    expect(view.result.current.installReports?.copilot).toEqual(
      freshDiagnostic,
    );
  });

  it("retains an initial scan when automatic retry or a newer diagnostic fails", async () => {
    const initialScan = deferred<ToolInstallationReport[]>();
    api.listToolInstallations.mockImplementationOnce(() => initialScan.promise);
    const view = await mountTools();
    await advance(2000);
    api.probeToolInstallations.mockRejectedValueOnce(new Error("scan failed"));
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    await act(async () => view.result.current.handleDiagnoseAll());
    const report = installationReport();
    await act(async () => initialScan.resolve([report]));
    expect(view.result.current.installReports?.copilot).toEqual(report);
    expect(log).toHaveBeenCalled();
  });

  it.each(["present", "scan failure"])(
    "retains a cached path when failed detection is followed by %s",
    async (result) => {
      api.getToolVersions.mockImplementation(async (names: string[]) =>
        names.map((name) => version(name)),
      );
      const report = installationReport();
      api.listToolInstallations.mockResolvedValueOnce([report]);
      const view = await mountTools();
      api.getToolVersions.mockResolvedValueOnce([version("copilot", false)]);
      const log = vi.spyOn(console, "error").mockImplementation(() => {});
      if (result === "present") {
        api.listToolInstallations.mockResolvedValueOnce([report]);
      } else {
        api.listToolInstallations.mockRejectedValueOnce(
          new Error("scan failed"),
        );
      }
      await act(async () => view.result.current.retryToolDetection("copilot"));
      expect(
        view.result.current.toolVersionByName.get("copilot")?.version,
      ).toBeNull();
      expect(view.result.current.installReports?.copilot).toEqual(report);
      expect(api.listToolInstallations).toHaveBeenLastCalledWith(["copilot"]);
      expect(view.result.current.loadingTools.copilot).toBe(false);
      if (result === "scan failure") expect(log).toHaveBeenCalled();
    },
  );

  it("refreshes a stale installation path when background detection loses the version", async () => {
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) => version(name)),
    );
    api.listToolInstallations.mockResolvedValueOnce([installationReport()]);
    const view = await mountTools();
    await advance(600_001);
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) => version(name, name !== "copilot")),
    );
    api.listToolInstallations.mockResolvedValueOnce([
      installationReport({ installs: [] }),
    ]);
    const { checkToolUpdatesInBackground } = await import(
      "@/components/apps/useToolManagement"
    );
    await act(async () => checkToolUpdatesInBackground());
    expect(
      view.result.current.toolVersionByName.get("copilot")?.version,
    ).toBeNull();
    expect(view.result.current.installReports?.copilot?.installs).toEqual([]);
    expect(api.listToolInstallations).toHaveBeenLastCalledWith(["copilot"]);
    await advance(3000);
    expect(api.getToolVersions).toHaveBeenCalledTimes(2 * toolCount + 1);
  });

  it("does not resurrect an uninstalled path from an earlier scan", async () => {
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) => version(name)),
    );
    const initialScan = deferred<ToolInstallationReport[]>();
    api.listToolInstallations.mockImplementationOnce(() => initialScan.promise);
    const view = await mountTools();
    const versionRefresh = deferred<ToolVersion[]>();
    api.getToolVersions.mockImplementationOnce(() => versionRefresh.promise);
    let uninstall!: Promise<void>;
    await act(async () => {
      uninstall = view.result.current.handleRunToolAction(
        ["copilot"],
        "uninstall",
      );
    });
    await act(async () => initialScan.resolve([installationReport()]));
    expect(view.result.current.installReports?.copilot).toBeUndefined();
    await act(async () => {
      versionRefresh.resolve([version("copilot", false)]);
      await uninstall;
    });
    expect(view.result.current.installReports?.copilot).toBeUndefined();
    expect(view.result.current.busyTools.has("copilot")).toBe(false);
  });

  it.each(["mounted", "remounted"])(
    "schedules short retry after a background failure and delayed scan (%s)",
    async (mode) => {
      api.getToolVersions.mockImplementation(async (names: string[]) =>
        names.map((name) => version(name)),
      );
      api.listToolInstallations.mockResolvedValueOnce([installationReport()]);
      const first = await mountTools();
      if (mode === "remounted") first.unmount();
      await advance(600_001);
      api.getToolVersions.mockImplementation(async (names: string[]) =>
        names.map((name) => version(name, name !== "copilot")),
      );
      const pendingScan = deferred<ToolInstallationReport[]>();
      api.listToolInstallations.mockImplementationOnce(
        () => pendingScan.promise,
      );
      const { checkToolUpdatesInBackground } = await import(
        "@/components/apps/useToolManagement"
      );
      let background!: Promise<void>;
      await act(async () => {
        background = checkToolUpdatesInBackground();
      });
      const active = mode === "remounted" ? await mountTools() : first;
      expect(
        active.result.current.toolVersionByName.get("copilot")?.version,
      ).toBeNull();
      if (mode === "mounted") await advance(3000);
      expect(api.getToolVersions).toHaveBeenCalledTimes(2 * toolCount);
      await act(async () => {
        pendingScan.resolve([installationReport()]);
        await background;
      });
      await advance(3000);
      expect(api.getToolVersions).toHaveBeenCalledTimes(2 * toolCount + 1);
    },
  );

  it("does not suppress reinstall with an initial scan older than the latest failed retry", async () => {
    const initialScan = deferred<ToolInstallationReport[]>();
    api.listToolInstallations.mockImplementationOnce(() => initialScan.promise);
    const view = await mountTools();
    await advance(2000);
    api.listToolInstallations.mockResolvedValueOnce([
      installationReport({ installs: [] }),
    ]);
    await act(async () => view.result.current.retryToolDetection("copilot"));
    await act(async () => initialScan.resolve([installationReport()]));
    expect(view.result.current.installReports?.copilot?.installs).toEqual([]);
    expect(api.listToolInstallations).toHaveBeenLastCalledWith(["copilot"]);
  });
});
