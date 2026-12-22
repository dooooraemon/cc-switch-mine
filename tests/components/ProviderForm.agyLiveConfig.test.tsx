import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const toastMocks = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));

vi.mock("sonner", () => ({
  toast: {
    error: toastMocks.error,
    success: toastMocks.success,
    info: vi.fn(),
  },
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

vi.mock("@/components/providers/forms/hooks", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@/components/providers/forms/hooks")>();
  const signedOut = {
    isAuthenticated: false,
    isStatusSuccess: true,
    isStatusError: false,
    accounts: [],
  };
  return {
    ...actual,
    useCopilotAuth: () => signedOut,
    useCodexOauth: () => signedOut,
  };
});

const REFERENCE_LIVE_CONFIG = {
  gateway: {
    apiKey: "<YOUR_API_KEY>",
    enabled: true,
    url: "https://ag.fbox360.com/v1",
    wireProtocol: "openai",
  },
  models: {
    defaultModelId: "deepseek-flash",
    list: [
      {
        modelId: "gemini-4-neon",
        provider: "google",
        maxTokens: 1048576,
        maxOutputTokens: 65536,
        supportsThinking: true,
        thinkingBudget: 16384,
      },
      {
        modelId: "gemini-4-carbon",
        provider: "google",
        maxTokens: 1048576,
        maxOutputTokens: 65536,
        supportsThinking: true,
        thinkingBudget: 16384,
      },
      {
        modelId: "gemini-helium",
        provider: "google",
        maxTokens: 1048576,
        maxOutputTokens: 65536,
        supportsThinking: true,
        thinkingBudget: 8192,
      },
      {
        modelId: "gemini-4-hydrogen",
        provider: "google",
        maxTokens: 1048576,
        maxOutputTokens: 65536,
        supportsThinking: true,
        thinkingBudget: 8192,
      },
      {
        modelId: "deepseek-flash",
        maxTokens: 1048576,
        maxOutputTokens: 393216,
        supportsThinking: true,
        thinkingBudget: 8192,
        supportsThoughtCirculation: true,
      },
      {
        modelId: "gpt-6.3-astra",
        provider: "openai",
        maxTokens: 272000,
        maxOutputTokens: 128000,
        supportsThinking: true,
        thinkingBudget: 16384,
        supportsThoughtCirculation: true,
      },
    ],
  },
  userSettings: {
    verboseConversationSteps: true,
  },
};

function projectAgyLiveConfig(settingsConfig: Record<string, unknown>) {
  const env = (settingsConfig.env ?? {}) as Record<string, unknown>;
  const gateway = (settingsConfig.gateway ?? {}) as Record<string, unknown>;
  const wireProtocol = gateway.wireProtocol === "openai" ? "openai" : "genai";
  const modelIds = Array.isArray(gateway.models)
    ? (gateway.models as string[])
    : [];
  const modelOptions = (gateway.modelOptions ?? {}) as Record<
    string,
    Record<string, unknown>
  >;

  const liveGateway: Record<string, unknown> = {
    enabled: true,
    apiKey: typeof env.GEMINI_API_KEY === "string" ? env.GEMINI_API_KEY : "",
    url:
      typeof env.GOOGLE_GEMINI_BASE_URL === "string"
        ? env.GOOGLE_GEMINI_BASE_URL
        : "",
    wireProtocol,
  };
  if (gateway.upstreamApiFormat === "openai_responses") {
    liveGateway.upstreamApiFormat = "openai_responses";
  }

  const projected: Record<string, unknown> = {
    gateway: liveGateway,
  };
  if (modelIds.length > 0) {
    projected.models = {
      defaultModelId:
        typeof gateway.defaultModel === "string"
          ? gateway.defaultModel
          : modelIds[0],
      list: modelIds.map((id) => {
        const {
          effortVariants: _ev,
          defaultEffort: _de,
          ...rest
        } = modelOptions[id] ?? {};
        return { modelId: id, ...rest };
      }),
    };
  }
  return projected;
}

describe("ProviderForm Antigravity liveConfig preservation", () => {
  let projectionCalls: number;

  beforeEach(() => {
    projectionCalls = 0;
    toastMocks.error.mockClear();
    if (!Element.prototype.scrollIntoView) {
      Element.prototype.scrollIntoView = vi.fn();
    }
    server.use(
      http.post(
        "http://tauri.local/get_provider_editor_view",
        async ({ request }) => {
          projectionCalls += 1;
          const { settingsConfig = {} } = (await request.json()) as {
            settingsConfig?: Record<string, unknown>;
          };
          return HttpResponse.json({
            settings: {
              ...settingsConfig,
              liveConfig: projectAgyLiveConfig(settingsConfig),
            },
            inactive: [],
          });
        },
      ),
    );
  });

  it("keeps bare model IDs and extension fields after pasting into an empty form and switching upstreamApiFormat through 300ms re-projection", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="agy"
          submitLabel="save-provider"
          onSubmit={onSubmit}
          onCancel={vi.fn()}
        />
      </QueryClientProvider>,
    );

    const editors = await screen.findAllByTestId("json-editor");
    const liveEditor = editors[editors.length - 1] as HTMLTextAreaElement;

    // 空表单粘贴参考 JSON 形态。
    fireEvent.change(liveEditor, {
      target: { value: JSON.stringify(REFERENCE_LIVE_CONFIG, null, 2) },
    });

    // 填写名称与 Key，避免软校验弹窗拦截直接提交。
    fireEvent.change(screen.getByPlaceholderText("provider.namePlaceholder"), {
      target: { value: "Relay Responses" },
    });
    const apiKeyInput = screen.getByLabelText("API Key");
    fireEvent.change(apiKeyInput, { target: { value: "sk-test-key" } });

    // 切到 OpenAI 协议后再将 upstreamApiFormat 切换为 openai_responses。
    await user.click(
      screen.getByRole("combobox", { name: "provider.form.agy.protocol" }),
    );
    await user.click(
      await screen.findByRole("option", {
        name: "provider.form.agy.protocolOpenai",
      }),
    );

    const callsBeforeFormatSwitch = projectionCalls;
    await user.click(
      screen.getByRole("combobox", {
        name: "provider.form.agy.upstreamApiFormat",
      }),
    );
    await user.click(
      await screen.findByRole("option", {
        name: "provider.form.agy.upstreamApiFormatResponses",
      }),
    );

    // 等待 300ms 重投影完成并确认新投影已回写到编辑器。
    await waitFor(
      () => {
        expect(projectionCalls).toBeGreaterThan(callsBeforeFormatSwitch);
        const current = JSON.parse(
          liveEditor.value,
        ) as typeof REFERENCE_LIVE_CONFIG & {
          gateway: { upstreamApiFormat?: string };
        };
        expect(current.gateway.upstreamApiFormat).toBe("openai_responses");
      },
      { timeout: 2000 },
    );

    const projectedAfter = JSON.parse(
      liveEditor.value,
    ) as typeof REFERENCE_LIVE_CONFIG;
    expect(projectedAfter.models.defaultModelId).toBe("deepseek-flash");
    expect(projectedAfter.models.list.map((m) => m.modelId)).toEqual([
      "deepseek-flash",
      "gemini-4-neon",
      "gemini-4-carbon",
      "gemini-helium",
      "gemini-4-hydrogen",
      "gpt-6.3-astra",
    ]);
    for (const model of projectedAfter.models.list) {
      expect(model.modelId).not.toMatch(/-(low|medium|high|xhigh|max)$/);
    }
    const byId = Object.fromEntries(
      projectedAfter.models.list.map((m) => [m.modelId, m]),
    );
    expect(byId["gemini-4-neon"]).toMatchObject({
      provider: "google",
      supportsThinking: true,
      thinkingBudget: 16384,
    });
    expect(byId["deepseek-flash"]).toMatchObject({
      supportsThinking: true,
      thinkingBudget: 8192,
      supportsThoughtCirculation: true,
    });
    expect(byId["gpt-6.3-astra"]).toMatchObject({
      provider: "openai",
      supportsThinking: true,
      thinkingBudget: 16384,
      supportsThoughtCirculation: true,
    });

    fireEvent.click(screen.getByRole("button", { name: "save-provider" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));

    const payload = JSON.parse(onSubmit.mock.calls[0][0].settingsConfig) as {
      gateway: {
        wireProtocol: string;
        upstreamApiFormat: string;
        defaultModel: string;
        models: string[];
        modelOptions: Record<string, Record<string, unknown>>;
      };
    };
    expect(payload.gateway.wireProtocol).toBe("openai");
    expect(payload.gateway.upstreamApiFormat).toBe("openai_responses");
    expect(payload.gateway.defaultModel).toBe("deepseek-flash");
    expect(payload.gateway.models).toEqual([
      "deepseek-flash",
      "gemini-4-neon",
      "gemini-4-carbon",
      "gemini-helium",
      "gemini-4-hydrogen",
      "gpt-6.3-astra",
    ]);
    expect(payload.gateway.modelOptions["gemini-4-neon"]).toMatchObject({
      provider: "google",
      supportsThinking: true,
      thinkingBudget: 16384,
    });
    expect(payload.gateway.modelOptions["deepseek-flash"]).toMatchObject({
      supportsThinking: true,
      thinkingBudget: 8192,
      supportsThoughtCirculation: true,
    });
    expect(payload.gateway.modelOptions["gpt-6.3-astra"]).toMatchObject({
      provider: "openai",
      supportsThinking: true,
      thinkingBudget: 16384,
      supportsThoughtCirculation: true,
    });
  });

  it("blocks submit when pasted JSON contains maxTokens: 0", async () => {
    const onSubmit = vi.fn();

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="agy"
          submitLabel="save-provider"
          onSubmit={onSubmit}
          onCancel={vi.fn()}
        />
      </QueryClientProvider>,
    );

    const editors = await screen.findAllByTestId("json-editor");
    const liveEditor = editors[editors.length - 1] as HTMLTextAreaElement;

    fireEvent.change(liveEditor, {
      target: {
        value: JSON.stringify(
          {
            gateway: {
              apiKey: "sk-test",
              enabled: true,
              url: "https://ag.fbox360.com/v1",
              wireProtocol: "openai",
            },
            models: {
              defaultModelId: "gemini-4-neon",
              list: [
                {
                  modelId: "gemini-4-neon",
                  maxTokens: 0,
                  maxOutputTokens: 65536,
                },
              ],
            },
          },
          null,
          2,
        ),
      },
    });

    fireEvent.click(screen.getByRole("button", { name: "save-provider" }));

    await waitFor(() => expect(toastMocks.error).toHaveBeenCalled());
    expect(onSubmit).not.toHaveBeenCalled();
  });
});
