import { fireEvent, render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";
import type { UniversalProvider } from "@/types";

vi.mock("@/hooks/useDarkMode", () => ({
  useDarkMode: () => false,
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({ value }: { value: string }) => (
    <pre data-testid="json-editor">{value}</pre>
  ),
}));

vi.mock("@/components/ProviderIcon", () => ({
  ProviderIcon: () => null,
}));

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    children,
    footer,
  }: {
    isOpen: boolean;
    children: React.ReactNode;
    footer?: React.ReactNode;
  }) =>
    isOpen ? (
      <div>
        {children}
        {footer}
      </div>
    ) : null,
}));

const makeProvider = (id: string, apiKey: string): UniversalProvider => ({
  id,
  name: `Provider ${id}`,
  providerType: "custom_gateway",
  baseUrl: "https://api.example.com",
  apiKey,
  apps: { claude: true, codex: true },
  models: {},
});

describe("UniversalProviderFormModal state reset", () => {
  it("resets showApiKey to password mode when switching providers or reopening", () => {
    const first = makeProvider("p1", "sk-first");
    const second = makeProvider("p2", "sk-second");

    const { rerender } = render(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        editingProvider={first}
      />,
    );

    const apiKeyInput = () =>
      document.getElementById("apiKey") as HTMLInputElement;
    expect(apiKeyInput()).toHaveAttribute("type", "password");

    const toggleButton = apiKeyInput().parentElement?.querySelector("button");
    expect(toggleButton).not.toBeNull();
    fireEvent.click(toggleButton!);
    expect(apiKeyInput()).toHaveAttribute("type", "text");

    rerender(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        editingProvider={second}
      />,
    );
    expect(apiKeyInput()).toHaveAttribute("type", "password");
    expect(apiKeyInput()).toHaveValue("sk-second");

    fireEvent.click(apiKeyInput().parentElement!.querySelector("button")!);
    expect(apiKeyInput()).toHaveAttribute("type", "text");

    rerender(
      <UniversalProviderFormModal
        isOpen={false}
        onClose={vi.fn()}
        onSave={vi.fn()}
        editingProvider={second}
      />,
    );
    rerender(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        editingProvider={second}
      />,
    );
    expect(apiKeyInput()).toHaveAttribute("type", "password");
  });

  it("offers only custom_gateway preset without NewAPI", () => {
    const { container } = render(
      <UniversalProviderFormModal isOpen onClose={vi.fn()} onSave={vi.fn()} />,
    );
    expect(container.textContent).toContain("自定义网关");
    expect(container.textContent).not.toContain("NewAPI");
  });

  it("omits ANTHROPIC_MODEL from Claude JSON preview and falls back blank tier fields to main model", () => {
    const provider: UniversalProvider = {
      ...makeProvider("p-preview", "sk-preview"),
      apps: { claude: true, codex: false },
      models: {
        claude: {
          model: "claude-main",
          haikuModel: "claude-haiku",
          sonnetModel: "claude-sonnet",
          opusModel: "claude-opus",
        },
      },
    };

    const { getAllByTestId, getByDisplayValue } = render(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        editingProvider={provider}
      />,
    );

    const readClaudePreview = () =>
      JSON.parse(getAllByTestId("json-editor")[0].textContent || "{}") as {
        env: Record<string, string | undefined>;
      };

    expect(readClaudePreview().env).toEqual({
      ANTHROPIC_BASE_URL: "https://api.example.com",
      ANTHROPIC_AUTH_TOKEN: "sk-preview",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-haiku",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-sonnet",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-opus",
    });
    expect(readClaudePreview().env.ANTHROPIC_MODEL).toBeUndefined();

    // 清空 Haiku 输入框后，预览应回落到主模型且仍不包含 ANTHROPIC_MODEL
    const haikuInput = getByDisplayValue("claude-haiku") as HTMLInputElement;
    fireEvent.change(haikuInput, { target: { value: "   " } });

    expect(readClaudePreview().env.ANTHROPIC_DEFAULT_HAIKU_MODEL).toBe(
      "claude-main",
    );
    expect(readClaudePreview().env.ANTHROPIC_MODEL).toBeUndefined();

    // 再清空主模型输入框后，空的 Haiku 档位应回落到默认模型
    const mainInput = getByDisplayValue("claude-main") as HTMLInputElement;
    fireEvent.change(mainInput, { target: { value: "" } });

    expect(readClaudePreview().env.ANTHROPIC_DEFAULT_HAIKU_MODEL).toBe(
      "claude-sonnet-4-20250514",
    );
    expect(readClaudePreview().env.ANTHROPIC_MODEL).toBeUndefined();
  });
});
