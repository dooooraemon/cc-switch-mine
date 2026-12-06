import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { useEffect } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import type { ProviderFormValues } from "@/components/providers/forms/ProviderForm";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { providersApi } from "@/lib/api";
import type { ProviderEditorView } from "@/lib/api/providers";
import { usePresetStep } from "@/components/providers/forms/presetStep";
import { createPortal } from "react-dom";

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogContent: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogHeader: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogTitle: ({ children }: { children: React.ReactNode }) => (
    <h1>{children}</h1>
  ),
  DialogDescription: ({ children }: { children: React.ReactNode }) => (
    <p>{children}</p>
  ),
  DialogFooter: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
}));

let mockFormValues: ProviderFormValues;
let mockFormReady = true;
let mockHasPresetSelector = false;
// 表单把预设投影到配置文件上之后交给对话框的底（Codex、Gemini CLI、Grok Build）。
let mockProjectedBase: Record<string, unknown> | null = null;
// 投影成那份底的草稿（预设或模板）。
let mockProjectedDraft: Record<string, unknown> | undefined;
let submitReadyCallbacks: Array<(isReady: boolean) => void> = [];
let submittingCallbacks: Array<(submitting: boolean) => void> = [];
let stackLayoutCallbacks: Array<(stackLayout: boolean) => void> = [];
// 对话框是否把「统一供应商」入口交给表单：只有 `showUniversalTab` 为真时才传。
let universalProps: {
  onUniversalPresetSelect?: unknown;
  onManageUniversalProviders?: unknown;
} = {};

vi.mock("@/components/providers/forms/ProviderForm", () => ({
  ProviderForm: ({
    onSubmit,
    onSubmitReadyChange,
    onSubmittingChange,
    onStackLayoutChange,
    onManageAuthAccounts,
    onEditorBaseChange,
    onUniversalPresetSelect,
    onManageUniversalProviders,
  }: {
    onSubmit: (values: ProviderFormValues) => void;
    onSubmitReadyChange?: (isReady: boolean) => void;
    onSubmittingChange?: (submitting: boolean) => void;
    onStackLayoutChange?: (stackLayout: boolean) => void;
    onManageAuthAccounts?: (target: "codex_oauth") => void;
    onEditorBaseChange?: (
      base: Record<string, unknown> | null,
      draft?: Record<string, unknown>,
    ) => void;
    onUniversalPresetSelect?: unknown;
    onManageUniversalProviders?: unknown;
  }) => {
    const presetStep = usePresetStep();
    const registerSelector = presetStep?.registerSelector;
    universalProps = { onUniversalPresetSelect, onManageUniversalProviders };
    useEffect(() => {
      if (mockHasPresetSelector) return registerSelector?.();
    }, [registerSelector]);
    useEffect(() => {
      if (onSubmitReadyChange) {
        submitReadyCallbacks.push(onSubmitReadyChange);
        onSubmitReadyChange(mockFormReady);
      }
    }, [onSubmitReadyChange]);
    useEffect(() => {
      if (onSubmittingChange) {
        submittingCallbacks.push(onSubmittingChange);
      }
    }, [onSubmittingChange]);
    useEffect(() => {
      if (onStackLayoutChange) {
        stackLayoutCallbacks.push(onStackLayoutChange);
      }
    }, [onStackLayoutChange]);
    useEffect(() => {
      onEditorBaseChange?.(mockProjectedBase, mockProjectedDraft);
    }, [onEditorBaseChange]);
    return (
      <form
        id="provider-form"
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit(mockFormValues);
        }}
      >
        {mockHasPresetSelector && presetStep?.step === "pick" && presetStep.host
          ? createPortal(
              <button type="button" onClick={() => presetStep.setStep("form")}>
                pick-preset
              </button>,
              presetStep.host,
            )
          : null}
        <button
          type="button"
          onClick={() => onManageAuthAccounts?.("codex_oauth")}
        >
          manage-auth
        </button>
      </form>
    );
  },
}));

vi.mock("@/components/providers/AuthSettingsPanel", () => ({
  AuthSettingsPanel: ({ target }: { target: string | null }) =>
    target ? <div data-testid="auth-settings-panel">{target}</div> : null,
}));

describe("AddProviderDialog", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    mockFormReady = true;
    mockHasPresetSelector = false;
    mockProjectedBase = null;
    mockProjectedDraft = undefined;
    submitReadyCallbacks = [];
    submittingCallbacks = [];
    stackLayoutCallbacks = [];
    mockFormValues = {
      name: "Test Provider",
      websiteUrl: "https://provider.example.com",
      settingsConfig: JSON.stringify({ env: {}, config: {} }),
      meta: {
        custom_endpoints: {
          "https://api.new-endpoint.com": {
            url: "https://api.new-endpoint.com",
            addedAt: 1,
          },
        },
      },
    };
  });

  it("opens without a fade while Claude's live base loads, then shows the picker", async () => {
    let resolveView!: (view: ProviderEditorView) => void;
    vi.spyOn(providersApi, "getEditorView").mockReturnValue(
      new Promise((resolve) => {
        resolveView = resolve;
      }),
    );
    mockHasPresetSelector = true;
    render(
      <AddProviderDialog
        open
        appId="claude"
        onOpenChange={vi.fn()}
        onSubmit={vi.fn()}
      />,
    );
    expect(
      screen
        .getByRole("heading", { name: "provider.addNewProvider" })
        .closest(".bg-app"),
    ).toHaveStyle({ opacity: "1" });
    expect(screen.getByText("common.loading")).toBeInTheDocument();
    expect(document.getElementById("provider-form")).toBeNull();

    await act(async () => {
      resolveView({ settings: {}, inactive: [] });
    });
    const heading = screen.getByRole("heading", {
      name: "provider.addNewProvider",
    });
    expect(heading.closest(".bg-app")).toHaveStyle({ opacity: "1" });
    fireEvent.click(screen.getByRole("button", { name: "pick-preset" }));
    expect(
      screen.getByRole("button", { name: "common.add" }),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "providerPreset.backToPick" }),
    );
    expect(
      screen.getByRole("button", { name: "pick-preset" }),
    ).toBeInTheDocument();
  });

  it("falls back to the form when Claude's live base cannot be read", async () => {
    vi.spyOn(providersApi, "getEditorView").mockRejectedValue(
      new Error("invalid settings.json"),
    );
    render(
      <AddProviderDialog
        open
        appId="claude"
        onOpenChange={vi.fn()}
        onSubmit={vi.fn()}
      />,
    );
    expect(
      await screen.findByRole("button", { name: "common.add" }),
    ).toBeEnabled();
  });

  it("ignores a closed Claude request when loading the next opening's form", async () => {
    const resolvers: Array<(view: ProviderEditorView) => void> = [];
    vi.spyOn(providersApi, "getEditorView").mockImplementation(
      () => new Promise((resolve) => resolvers.push(resolve)),
    );
    const props = {
      appId: "claude" as const,
      onOpenChange: vi.fn(),
      onSubmit: vi.fn(),
    };
    const { rerender } = render(<AddProviderDialog open {...props} />);
    rerender(<AddProviderDialog open={false} {...props} />);
    rerender(<AddProviderDialog open {...props} />);
    await act(async () => resolvers[0]({ settings: {}, inactive: [] }));
    expect(
      screen.queryByRole("button", { name: "manage-auth" }),
    ).not.toBeInTheDocument();
    await act(async () => resolvers[1]({ settings: {}, inactive: [] }));
    expect(
      screen.getByRole("button", { name: "manage-auth" }),
    ).toBeInTheDocument();
  });

  it("使用 ProviderForm 返回的自定义端点", async () => {
    const handleSubmit = vi.fn().mockResolvedValue(undefined);
    const handleOpenChange = vi.fn();

    render(
      <AddProviderDialog
        open
        onOpenChange={handleOpenChange}
        appId="claude"
        onSubmit={handleSubmit}
      />,
    );

    // Claude 的表单要等 live 底读回来才渲染。
    await screen.findByRole("button", { name: "manage-auth" });
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.add",
      }),
    );

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));

    const submitted = handleSubmit.mock.calls[0][0];
    expect(submitted.meta?.custom_endpoints).toEqual(
      mockFormValues.meta?.custom_endpoints,
    );
    // 保存时带上打开时的 live 底，后端据此把全局改动写进 live、三方比较。
    expect(submitted.editorSave).toEqual({ base: {}, onConflict: "refuse" });
    expect(handleOpenChange).toHaveBeenCalledWith(false);
  });

  it("在缺少自定义端点时回退到配置中的 baseUrl", async () => {
    const handleSubmit = vi.fn().mockResolvedValue(undefined);

    mockFormValues = {
      name: "Base URL Provider",
      websiteUrl: "",
      settingsConfig: JSON.stringify({
        env: { ANTHROPIC_BASE_URL: "https://claude.base" },
        config: {},
      }),
    };

    render(
      <AddProviderDialog
        open
        onOpenChange={vi.fn()}
        appId="claude"
        onSubmit={handleSubmit}
      />,
    );

    await screen.findByRole("button", { name: "manage-auth" });
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.add",
      }),
    );

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));

    const submitted = handleSubmit.mock.calls[0][0];
    expect(submitted.meta?.custom_endpoints).toEqual({
      "https://claude.base": {
        url: "https://claude.base",
        addedAt: expect.any(Number),
        lastUsed: undefined,
      },
    });
  });

  it.each(["codex"] as const)(
    "%s 新增时带上表单投影出的底，和编辑器同一套保存规则",
    async (appId) => {
      const handleSubmit = vi.fn().mockResolvedValue(undefined);
      const projected = { config: '[ui]\ntheme = "dark"\n' };
      const draft = { config: "" };
      mockProjectedBase = projected;
      mockProjectedDraft = draft;
      mockFormValues = {
        name: "Draft",
        websiteUrl: "",
        settingsConfig: JSON.stringify(projected),
      };

      render(
        <AddProviderDialog
          open
          onOpenChange={vi.fn()}
          appId={appId}
          onSubmit={handleSubmit}
        />,
      );

      await screen.findByRole("button", { name: "manage-auth" });
      fireEvent.click(
        await screen.findByRole("button", { name: "common.add" }),
      );

      await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
      expect(handleSubmit.mock.calls[0][0].editorSave).toEqual({
        base: projected,
        draft,
        onConflict: "refuse",
      });
    },
  );

  it("投影还没回来或失败时只存供应商，不带底", async () => {
    const handleSubmit = vi.fn().mockResolvedValue(undefined);
    mockProjectedBase = null;
    mockFormValues = {
      name: "Draft",
      websiteUrl: "",
      settingsConfig: JSON.stringify({ auth: {}, config: "" }),
    };

    render(
      <AddProviderDialog
        open
        onOpenChange={vi.fn()}
        appId="codex"
        onSubmit={handleSubmit}
      />,
    );

    await screen.findByRole("button", { name: "manage-auth" });
    fireEvent.click(await screen.findByRole("button", { name: "common.add" }));

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
    expect(handleSubmit.mock.calls[0][0].editorSave).toBeUndefined();
  });

  it("submits the optional managed account from the Codex Official preset", async () => {
    const handleSubmit = vi.fn().mockResolvedValue(undefined);
    const officialPresetIndex = codexProviderPresets.findIndex(
      (preset) =>
        preset.category === "official" && preset.providerType === "codex_oauth",
    );
    expect(officialPresetIndex).toBeGreaterThanOrEqual(0);

    mockFormValues = {
      name: "OpenAI Official",
      websiteUrl: "https://chatgpt.com/codex",
      settingsConfig: JSON.stringify({ auth: {}, config: "" }),
      presetId: `codex-${officialPresetIndex}`,
      presetCategory: "official",
      meta: {
        providerType: "codex_oauth",
        authBinding: {
          source: "managed_account",
          authProvider: "codex_oauth",
          accountId: "acct-managed",
        },
      },
    };

    render(
      <AddProviderDialog
        open
        onOpenChange={vi.fn()}
        appId="codex"
        onSubmit={handleSubmit}
      />,
    );

    fireEvent.click(await screen.findByRole("button", { name: "common.add" }));

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
    expect(handleSubmit).toHaveBeenCalledWith(
      expect.objectContaining({
        category: "official",
        meta: expect.objectContaining({
          authBinding: {
            source: "managed_account",
            authProvider: "codex_oauth",
            accountId: "acct-managed",
          },
        }),
      }),
    );
    expect(handleSubmit.mock.calls[0][0]).not.toHaveProperty(
      "ensureCodexOfficialSeed",
    );
  });

  it("clears the nested auth panel before the dialog reopens", async () => {
    const props = {
      onOpenChange: vi.fn(),
      appId: "codex" as const,
      onSubmit: vi.fn(),
    };
    const { rerender } = render(<AddProviderDialog open {...props} />);

    fireEvent.click(screen.getByRole("button", { name: "manage-auth" }));
    expect(screen.getByTestId("auth-settings-panel")).toHaveTextContent(
      "codex_oauth",
    );

    rerender(<AddProviderDialog open={false} {...props} />);
    rerender(<AddProviderDialog open {...props} />);

    await waitFor(() => {
      expect(
        screen.queryByTestId("auth-settings-panel"),
      ).not.toBeInTheDocument();
    });
  });

  // 统一供应商只能投影到 Claude Code / Codex（后端 `UniversalProviderApps`），
  // 所以对话框对 agy 不能把入口交给表单；Claude Code 作为对照必须照旧传。
  it("只有能接收统一供应商的应用才拿到统一预设入口", async () => {
    const { rerender } = render(
      <AddProviderDialog
        open
        onOpenChange={vi.fn()}
        appId="agy"
        onSubmit={vi.fn()}
      />,
    );
    await screen.findByRole("button", { name: "common.add" });
    expect(universalProps.onUniversalPresetSelect).toBeUndefined();
    expect(universalProps.onManageUniversalProviders).toBeUndefined();

    rerender(
      <AddProviderDialog
        open
        onOpenChange={vi.fn()}
        appId="claude"
        onSubmit={vi.fn()}
      />,
    );
    await waitFor(() =>
      expect(universalProps.onUniversalPresetSelect).toBeTypeOf("function"),
    );
    expect(universalProps.onManageUniversalProviders).toBeTypeOf("function");
  });

  it("resets stackLayout and submitting state when switching appId or reopening", async () => {
    const props = {
      onOpenChange: vi.fn(),
      onSubmit: vi.fn(),
    };
    const { rerender } = render(
      <AddProviderDialog open appId="codex" {...props} />,
    );

    const addButton = await screen.findByRole("button", { name: "common.add" });
    await waitFor(() => expect(stackLayoutCallbacks.length).toBeGreaterThan(0));

    act(() => {
      stackLayoutCallbacks.at(-1)?.(true);
      submittingCallbacks.at(-1)?.(true);
    });
    expect(screen.getByText("Codex（聚合模式）")).toBeInTheDocument();
    expect(addButton).toBeDisabled();

    rerender(<AddProviderDialog open appId="agy" {...props} />);
    await waitFor(() =>
      expect(screen.queryByText("Codex（聚合模式）")).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("button", { name: "common.add" })).toBeEnabled();

    act(() => submittingCallbacks.at(-1)?.(true));
    expect(screen.getByRole("button", { name: "common.add" })).toBeDisabled();

    rerender(<AddProviderDialog open={false} appId="agy" {...props} />);
    rerender(<AddProviderDialog open appId="agy" {...props} />);
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "common.add" })).toBeEnabled(),
    );
  });

  it("does not close a newly opened dialog when a previous app save resolves late", async () => {
    let resolveSave!: () => void;
    const handleSubmit = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          resolveSave = resolve;
        }),
    );
    const handleOpenChange = vi.fn();

    const { rerender } = render(
      <AddProviderDialog
        open
        onOpenChange={handleOpenChange}
        appId="codex"
        onSubmit={handleSubmit}
      />,
    );

    fireEvent.click(await screen.findByRole("button", { name: "common.add" }));
    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));

    rerender(
      <AddProviderDialog
        open={false}
        onOpenChange={handleOpenChange}
        appId="codex"
        onSubmit={handleSubmit}
      />,
    );
    rerender(
      <AddProviderDialog
        open
        onOpenChange={handleOpenChange}
        appId="agy"
        onSubmit={handleSubmit}
      />,
    );
    handleOpenChange.mockClear();

    await act(async () => {
      resolveSave();
    });

    expect(handleOpenChange).not.toHaveBeenCalled();
  });
});
