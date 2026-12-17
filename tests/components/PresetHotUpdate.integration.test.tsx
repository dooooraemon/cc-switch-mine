import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { QueryClientProvider } from "@tanstack/react-query";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import {
  ProviderPresetSelector,
  type PresetEntry,
} from "@/components/providers/forms/ProviderPresetSelector";
import { ProbeModelsPicker } from "@/components/providers/forms/ProbeModelsPicker";
import { AboutSection } from "@/components/settings/AboutSection";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import {
  BUILTIN_PRESET_MANIFEST_VERSION,
  getEffectivePresetMeta,
  resetRemotePresetsStore,
  setRemotePresetsPayload,
  useEffectiveClaudePresets,
} from "@/lib/presetRegistry";
import type {
  PresetRefreshResult,
  RemotePresetManifest,
  RemotePresetsPayload,
} from "@/lib/api/preset-sync";
import { REPO_PRESET_MANIFEST } from "../utils/presetManifestFixture";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useMemo } from "react";

const presetApi = vi.hoisted(() => ({
  getCachedRemotePresets: vi.fn(),
  refreshRemotePresets: vi.fn(),
  getPresetSyncStatus: vi.fn(),
}));

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));

vi.mock("@/lib/api/preset-sync", () => ({
  PRESETS_UPDATED_EVENT: "presets-updated",
  presetSyncApi: presetApi,
}));

vi.mock("@/lib/toast", () => ({ toast: toastMocks }));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      if (options) {
        const entry = Object.entries(options).find(
          ([name, value]) =>
            name !== "defaultValue" && typeof value === "string",
        );
        if (entry) return `${key}:${entry[1]}`;
      }
      return key;
    },
  }),
}));

vi.mock("@/contexts/UpdateContext", () => ({
  useUpdate: () => ({
    hasUpdate: false,
    updateInfo: null,
    checkUpdate: vi.fn(async () => false),
    resetDismiss: vi.fn(),
    isChecking: false,
    autoUpdateSupported: true,
    autoUpdateDownloading: false,
    readyUpdate: null,
    downloadProgress: null,
    clearDownloadProgress: vi.fn(),
    refreshAutoUpdate: vi.fn(async () => {}),
    startAutoDownload: vi.fn(async () => {}),
  }),
}));

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn(async () => "4.0.60"),
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      data-testid="json-editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("@/components/ProviderIcon", () => ({
  ProviderIcon: ({ name }: { name: string }) => (
    <span data-testid="provider-icon" data-name={name} />
  ),
}));

vi.mock("@/components/providers/forms/CodexOAuthSection", () => ({
  CodexOAuthSection: () => <div data-testid="codex-oauth-section" />,
}));

vi.mock("@/components/providers/forms/hooks", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@/components/providers/forms/hooks")>();
  return {
    ...actual,
    useCopilotAuth: () => ({
      isAuthenticated: false,
      isStatusSuccess: true,
      isStatusError: false,
      accounts: [],
    }),
    useCodexOauth: () => ({
      isAuthenticated: false,
      isStatusSuccess: true,
      isStatusError: false,
      defaultAccountId: null,
      accounts: [],
    }),
  };
});

vi.mock("@/components/ui/dialog", () => {
  const Passthrough = ({ children }: { children?: React.ReactNode }) => (
    <div>{children}</div>
  );
  return {
    Dialog: Passthrough,
    DialogContent: Passthrough,
    DialogHeader: Passthrough,
    DialogTitle: Passthrough,
    DialogDescription: Passthrough,
    DialogFooter: Passthrough,
  };
});

const BASE_VERSION = "2026.12.13.2";
const HOT_VERSION = "2026.12.13.9";
const LATEST_VERSION = "2026.12.13.10";

function makePayload(
  version: string,
  manifest: RemotePresetManifest | null,
): RemotePresetsPayload {
  return {
    manifest,
    effectiveVersion: version,
    builtinVersion: BUILTIN_PRESET_MANIFEST_VERSION,
    source: manifest ? "remote" : "builtin",
    sourceUrl:
      "https://raw.githubusercontent.com/dooooraemon/cc-switch-mine/main/presets/manifest.json",
    fetchedAt: manifest ? 1_700_000_000_000 : null,
    lastCheckedAt: 1_700_000_100_000,
    notes: manifest?.notes ?? null,
  };
}

const emptyManifest = (version: string): RemotePresetManifest => ({
  schemaVersion: 1,
  manifestVersion: version,
  claude: { upsert: [], hide: [] },
});

const hotClaudePreset = ((): ProviderPreset => {
  const flexem = REPO_PRESET_MANIFEST.claude?.upsert?.find(
    (preset) => preset.name === "Flexem-GPT",
  );
  if (!flexem) throw new Error("Flexem-GPT preset missing");
  return {
    ...flexem,
    stackModels: [
      ...(flexem.stackModels ?? []),
      {
        model: "gpt-hot-model",
        displayName: "gpt-hot-model",
        oneM: true,
        autoCompactWindow: 850000,
      },
    ],
  };
})();

describe("preset hot update integration", () => {
  beforeEach(() => {
    resetRemotePresetsStore();
    presetApi.getCachedRemotePresets.mockReset();
    presetApi.refreshRemotePresets.mockReset();
    presetApi.getPresetSyncStatus.mockReset();
    presetApi.getPresetSyncStatus.mockResolvedValue({
      enabled: true,
      effectiveVersion: BASE_VERSION,
      builtinVersion: BUILTIN_PRESET_MANIFEST_VERSION,
      source: "builtin",
      sourceUrl: "",
      fetchedAt: null,
      lastCheckedAt: null,
      notes: null,
      lastError: null,
    });
    toastMocks.success.mockReset();
    toastMocks.error.mockReset();
  });

  afterEach(() => {
    // 先卸载组件再重置外部 store：反向顺序会在组件仍订阅时通知 store，
    // 触发未包裹 act(...) 的状态更新告警。
    cleanup();
    resetRemotePresetsStore();
  });

  it("applies a hot-updated preset to the edit draft and keeps the API key", async () => {
    const user = userEvent.setup();
    setRemotePresetsPayload(makePayload(BASE_VERSION, REPO_PRESET_MANIFEST));

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="claude"
          submitLabel="save"
          onSubmit={vi.fn()}
          onCancel={vi.fn()}
          initialData={{
            name: "Flexem-GPT",
            websiteUrl: "https://chat.fbox360.com/",
            category: "third_party",
            settingsConfig: {
              env: {
                ANTHROPIC_BASE_URL: "https://ag.fbox360.com/v1/codex/responses",
                ANTHROPIC_AUTH_TOKEN: "sk-keep-me",
                ANTHROPIC_MODEL: "gpt-6.2-astra[1m]",
                CLAUDE_CODE_AUTO_COMPACT_WINDOW: "1000000",
                CLAUDE_CODE_SUBAGENT_MODEL: "deepseek-flash[1m]",
                CLAUDE_CODE_SUBAGENT_MODEL_FORCE: "1",
              },
            },
            meta: { apiFormat: "openai_responses", isFullUrl: true },
          }}
        />
      </QueryClientProvider>,
    );

    await user.click(
      await screen.findByRole("button", {
        name: "providerForm.applyPresetEdit.button",
      }),
    );
    expect(
      await screen.findByText("providerForm.applyPresetEdit.dialogTitle"),
    ).toBeInTheDocument();

    // 弹窗打开后再收到热更新：新模型应立即出现在可应用的预设里
    act(() => {
      setRemotePresetsPayload(
        makePayload(HOT_VERSION, {
          schemaVersion: 1,
          manifestVersion: HOT_VERSION,
          claude: { upsert: [hotClaudePreset], hide: [] },
        }),
      );
    });

    await user.click(await screen.findByRole("button", { name: /Flexem-GPT/ }));
    await user.click(
      screen.getByRole("button", {
        name: "providerForm.applyPresetEdit.apply",
      }),
    );

    await waitFor(() => {
      const editor = screen.getByTestId("json-editor") as HTMLTextAreaElement;
      expect(editor.value).toContain("gpt-hot-model");
      expect(editor.value).toContain("sk-keep-me");
      const parsed = JSON.parse(editor.value) as {
        env?: Record<string, unknown>;
      };
      expect(parsed.env?.ANTHROPIC_MODEL).toBeUndefined();
    });
  });

  it("shows the preset version and refreshes to newly published presets", async () => {
    const user = userEvent.setup();
    setRemotePresetsPayload(
      makePayload(BASE_VERSION, emptyManifest(BASE_VERSION)),
    );

    const hotPreset = {
      name: "Hot New Provider",
      websiteUrl: "https://hot.example.com/",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://api.hot.example.com",
          ANTHROPIC_AUTH_TOKEN: "",
        },
      },
      category: "third_party",
    } as unknown as ProviderPreset;
    const hotPayload = makePayload(HOT_VERSION, {
      schemaVersion: 1,
      manifestVersion: HOT_VERSION,
      claude: { upsert: [hotPreset], hide: [] },
    });
    const refreshResult: PresetRefreshResult = {
      updated: true,
      notModified: false,
      payload: hotPayload,
    };
    presetApi.refreshRemotePresets.mockResolvedValueOnce(refreshResult);

    function Harness() {
      const presets = useEffectiveClaudePresets();
      const entries = useMemo<PresetEntry[]>(
        () =>
          presets
            .map((preset, index) => ({
              id: `claude-${index}`,
              preset,
            }))
            .filter((entry) => !(entry.preset as ProviderPreset).hidden),
        [presets],
      );
      return (
        <ProviderPresetSelector
          selectedPresetId="custom"
          presetEntries={entries}
          onPresetChange={vi.fn()}
        />
      );
    }

    render(<Harness />);

    const badge = await screen.findByTestId("preset-version-badge");
    expect(badge).toHaveAttribute("data-version", BASE_VERSION);
    expect(screen.queryByText("Hot New Provider")).not.toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: "presetSync.refresh" }),
    );

    await waitFor(() =>
      expect(screen.getByTestId("preset-version-badge")).toHaveAttribute(
        "data-version",
        HOT_VERSION,
      ),
    );
    expect(await screen.findByText("Hot New Provider")).toBeInTheDocument();
    expect(getEffectivePresetMeta().effectiveVersion).toBe(HOT_VERSION);
  });

  it("reflects hot-updated probe models in the model picker", async () => {
    const user = userEvent.setup();
    setRemotePresetsPayload(
      makePayload(HOT_VERSION, {
        schemaVersion: 1,
        manifestVersion: HOT_VERSION,
        commonProbeModels: {
          "OpenAI (GPT)": ["gpt-hot-probe"],
          claude: ["claude-hot-probe"],
          mimo: ["mimo-hot-probe", "deepseek-hot-probe"],
        },
      }),
    );

    render(
      <ProbeModelsPicker
        getProbeConfig={() => ({
          baseUrl: "https://api.example.com",
          apiKey: "sk-test",
        })}
        configuredModelIds={[]}
        onAddModels={vi.fn()}
      />,
    );

    await user.click(
      screen.getByRole("button", { name: "providerForm.probeModels.button" }),
    );

    expect(await screen.findByText("gpt-hot-probe")).toBeInTheDocument();
    expect(screen.getByText("claude-hot-probe")).toBeInTheDocument();
    expect(screen.getByText("mimo-hot-probe")).toBeInTheDocument();
    // 未命中已知组名但能按模型名归类的进入对应厂商分组
    expect(screen.getByText("deepseek-hot-probe")).toBeInTheDocument();
  });

  it("shows preset status in AboutSection and refreshes it", async () => {
    const user = userEvent.setup();
    setRemotePresetsPayload(
      makePayload(HOT_VERSION, {
        schemaVersion: 1,
        manifestVersion: HOT_VERSION,
        notes: "Hot notes",
      }),
    );
    const latestPayload = makePayload(LATEST_VERSION, {
      schemaVersion: 1,
      manifestVersion: LATEST_VERSION,
    });
    presetApi.refreshRemotePresets.mockResolvedValueOnce({
      updated: true,
      notModified: false,
      payload: latestPayload,
    });

    const onAutoSave = vi.fn(async () => true);
    render(
      <AboutSection
        isPortable={false}
        presetSyncEnabled
        onAutoSave={onAutoSave}
      />,
    );

    const badge = screen.getByTestId("preset-sync-version");
    expect(badge).toHaveAttribute("data-version", HOT_VERSION);
    expect(badge).toHaveAttribute("data-source", "remote");
    expect(
      screen.getByText(`presetSync.versionShort:${HOT_VERSION}`),
    ).toBeInTheDocument();

    const autoSync = screen.getByRole("switch", {
      name: "presetSync.autoSync",
    });
    expect(autoSync).toBeChecked();
    await user.click(autoSync);
    await waitFor(() =>
      expect(onAutoSave).toHaveBeenCalledWith({ presetSyncEnabled: false }),
    );

    await user.click(
      screen.getByRole("button", { name: "presetSync.refresh" }),
    );

    await waitFor(() =>
      expect(screen.getByTestId("preset-sync-version")).toHaveAttribute(
        "data-version",
        LATEST_VERSION,
      ),
    );
    expect(toastMocks.success).toHaveBeenCalledWith(
      `presetSync.updated:${LATEST_VERSION}`,
    );
  });
});
