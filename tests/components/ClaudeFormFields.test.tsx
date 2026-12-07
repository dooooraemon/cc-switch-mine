import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ClaudeFormFields } from "@/components/providers/forms/ClaudeFormFields";
import { Form } from "@/components/ui/form";

const copilotApiMock = vi.hoisted(() => ({
  copilotGetModels: vi.fn(),
  copilotGetModelsForAccount: vi.fn(),
}));

const modelFetchApiMock = vi.hoisted(() => ({
  fetchCodexOauthModels: vi.fn(),
  fetchModelsForConfig: vi.fn(),
  modelFetchRequestHeaders: vi.fn(),
  showFetchModelsError: vi.fn(),
}));

vi.mock("@/lib/api/copilot", () => ({
  copilotGetModels: copilotApiMock.copilotGetModels,
  copilotGetModelsForAccount: copilotApiMock.copilotGetModelsForAccount,
}));

vi.mock("@/lib/api/model-fetch", async (importOriginal) => ({
  claudeModelFetchApiFormat: (
    await importOriginal<typeof import("@/lib/api/model-fetch")>()
  ).claudeModelFetchApiFormat,
  fetchCodexOauthModels: modelFetchApiMock.fetchCodexOauthModels,
  fetchModelsForConfig: modelFetchApiMock.fetchModelsForConfig,
  modelFetchRequestHeaders: modelFetchApiMock.modelFetchRequestHeaders,
  showFetchModelsError: modelFetchApiMock.showFetchModelsError,
}));

vi.mock("@/components/providers/forms/CopilotAuthSection", () => ({
  CopilotAuthSection: () => <div data-testid="copilot-auth-section" />,
}));

vi.mock("@/components/providers/forms/CodexOAuthSection", () => ({
  CodexOAuthSection: () => <div data-testid="codex-oauth-section" />,
}));

type ClaudeFormFieldsProps = ComponentProps<typeof ClaudeFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();

  return <Form {...form}>{children}</Form>;
};

const renderCopilotForm = (overrides: Partial<ClaudeFormFieldsProps> = {}) => {
  const props: ClaudeFormFieldsProps = {
    shouldShowApiKey: false,
    apiKey: "",
    onApiKeyChange: vi.fn(),
    category: "official",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    isCopilotPreset: true,
    usesOAuth: true,
    isCopilotAuthenticated: true,
    selectedGitHubAccountId: "gh-1",
    onGitHubAccountSelect: vi.fn(),
    isCodexOauthPreset: false,
    isCodexOauthAuthenticated: false,
    selectedCodexAccountId: null,
    onCodexAccountSelect: vi.fn(),
    codexFastMode: false,
    onCodexFastModeChange: vi.fn(),
    templateValueEntries: [],
    templateValues: {},
    templatePresetName: "",
    onTemplateValueChange: vi.fn(),
    shouldShowSpeedTest: false,
    baseUrl: "",
    onBaseUrlChange: vi.fn(),
    isEndpointModalOpen: false,
    onEndpointModalToggle: vi.fn(),
    onCustomEndpointsChange: vi.fn(),
    autoSelect: false,
    onAutoSelectChange: vi.fn(),
    showEndpointTools: true,
    shouldShowModelSelector: true,
    claudeModel: "",
    defaultHaikuModel: "",
    defaultHaikuModelName: "",
    defaultSonnetModel: "claude-sonnet",
    defaultSonnetModelName: "Claude Sonnet",
    defaultOpusModel: "",
    defaultOpusModelName: "",
    defaultFableModel: "",
    defaultFableModelName: "",
    subagentModel: "",
    onModelChange: vi.fn(),
    speedTestEndpoints: [],
    apiFormat: "anthropic",
    onApiFormatChange: vi.fn(),
    reasoningEffort: "auto",
    onReasoningEffortChange: vi.fn(),
    apiKeyField: "ANTHROPIC_AUTH_TOKEN",
    onApiKeyFieldChange: vi.fn(),
    isFullUrl: false,
    onFullUrlChange: vi.fn(),
    customUserAgent: "",
    onCustomUserAgentChange: vi.fn(),
    localProxyHeadersOverride: "",
    onLocalProxyHeadersOverrideChange: vi.fn(),
    localProxyBodyOverride: "",
    onLocalProxyBodyOverrideChange: vi.fn(),
    ...overrides,
  };

  const view = render(
    <FormShell>
      <ClaudeFormFields {...props} />
    </FormShell>,
  );

  return { ...view, props };
};

const renderCodexOauthForm = (overrides: Partial<ClaudeFormFieldsProps> = {}) =>
  renderCopilotForm({
    isCopilotPreset: false,
    isCopilotAuthenticated: false,
    selectedGitHubAccountId: null,
    isCodexOauthPreset: true,
    isCodexOauthAuthenticated: true,
    selectedCodexAccountId: "chatgpt-1",
    ...overrides,
  });

describe("ClaudeFormFields", () => {
  beforeEach(() => {
    copilotApiMock.copilotGetModels.mockResolvedValue({
      models: [],
      autoRoutingSupported: false,
    });
    copilotApiMock.copilotGetModelsForAccount.mockResolvedValue({
      models: [],
      autoRoutingSupported: false,
    });
    modelFetchApiMock.fetchCodexOauthModels.mockResolvedValue([]);
    modelFetchApiMock.fetchModelsForConfig.mockResolvedValue([]);
  });

  it("不会在 Copilot 表单打开时自动获取模型列表", () => {
    renderCopilotForm();

    expect(copilotApiMock.copilotGetModels).not.toHaveBeenCalled();
    expect(copilotApiMock.copilotGetModelsForAccount).not.toHaveBeenCalled();
  });

  it.each(["classic", "stack"] as const)(
    "Copilot %s 布局显示自动协议并禁用无效的手选格式",
    (variant) => {
      renderCopilotForm({ variant, apiFormat: "openai_responses" });
      const control = screen.getByRole("combobox", { name: "上游格式" });
      expect(control).toBeDisabled();
      expect(control).toHaveTextContent("copilot.automaticFormat");
      expect(screen.getByText(/copilot.automaticFormatHint/)).toBeVisible();
    },
  );

  it.each(["classic", "stack"] as const)(
    "%s 布局只在转成 OpenAI 格式时显示思考档位",
    (variant) => {
      const { unmount } = renderCopilotForm({
        variant,
        isCopilotPreset: false,
        apiFormat: "openai_chat",
      });
      expect(screen.getByRole("combobox", { name: "思考档位" })).toBeVisible();
      unmount();

      renderCopilotForm({
        variant,
        isCopilotPreset: false,
        apiFormat: "anthropic",
      });
      expect(screen.queryByRole("combobox", { name: "思考档位" })).toBeNull();
    },
  );

  it("Copilot 卡不显示思考档位", () => {
    renderCopilotForm({ apiFormat: "openai_chat" });
    expect(screen.queryByRole("combobox", { name: "思考档位" })).toBeNull();
  });

  it("点击获取模型列表后才请求当前 Copilot 账号的模型", async () => {
    renderCopilotForm({
      stackModelRows: [{ rowId: "r1", model: "m-a" }],
      onStackModelRowsChange: vi.fn(),
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "providerForm.fetchModels",
      }),
    );

    await waitFor(() => {
      expect(copilotApiMock.copilotGetModelsForAccount).toHaveBeenCalledWith(
        "gh-1",
      );
    });
    expect(copilotApiMock.copilotGetModels).not.toHaveBeenCalled();
  });

  it("不会在 Codex OAuth 表单打开时自动获取模型列表", () => {
    renderCodexOauthForm();

    expect(modelFetchApiMock.fetchCodexOauthModels).not.toHaveBeenCalled();
  });

  it("点击获取模型列表后才请求当前 Codex OAuth 账号的模型", async () => {
    renderCodexOauthForm({
      stackModelRows: [{ rowId: "r1", model: "m-a" }],
      onStackModelRowsChange: vi.fn(),
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "providerForm.fetchModels",
      }),
    );

    await waitFor(() => {
      expect(modelFetchApiMock.fetchCodexOauthModels).toHaveBeenCalledWith(
        "chatgpt-1",
      );
    });
  });

  it("Gemini Native 拉取模型时用 Google 的 API Key 头", async () => {
    modelFetchApiMock.fetchModelsForConfig.mockResolvedValueOnce([]);
    renderCopilotForm({
      isCopilotPreset: false,
      usesOAuth: false,
      category: "custom",
      shouldShowApiKey: true,
      apiKey: "AIza-test",
      baseUrl: "https://generativelanguage.googleapis.com",
      apiFormat: "gemini_native",
      stackModelRows: [{ rowId: "r1", model: "m-a" }],
      onStackModelRowsChange: vi.fn(),
    });

    // 非 Anthropic 格式的高级选项默认展开，直接点获取模型
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );

    await waitFor(() => {
      expect(modelFetchApiMock.fetchModelsForConfig).toHaveBeenCalledWith(
        "https://generativelanguage.googleapis.com",
        "AIza-test",
        false,
        undefined,
        "",
        { apiFormat: "google-generative-ai", requestHeaders: undefined },
      );
    });
  });

  it("模型行勾选 1M 即模型名的 [1m] 后缀，取消勾选去掉后缀", () => {
    const onStackModelRowsChange = vi.fn();
    renderCopilotForm({
      isCopilotPreset: false,
      usesOAuth: false,
      baseUrl: "https://relay.example",
      apiKey: "sk-test",
      stackModelRows: [{ rowId: "r1", model: "glm-5.3-flash[1m]" }],
      onStackModelRowsChange,
    });

    const modelInput = screen.getByRole("textbox", { name: "实际请求模型" });
    expect(modelInput).toHaveDisplayValue("glm-5.3-flash[1m]");
    const row = modelInput.closest(".grid")!;
    const checkbox = within(row as HTMLElement).getByRole("checkbox");
    expect(checkbox).toBeChecked();

    fireEvent.click(checkbox);
    expect(onStackModelRowsChange).toHaveBeenCalled();
    const rows = onStackModelRowsChange.mock.calls[0][0] as Array<{
      model: string;
      oneM?: boolean;
    }>;
    expect(rows[0].model).toBe("glm-5.3-flash");
    expect(rows[0].oneM).toBeFalsy();
  });

  it("Haiku 四档输入框已被多模型列表取代：不再渲染 Haiku 行", () => {
    renderCopilotForm({
      isCopilotPreset: false,
      usesOAuth: false,
      defaultHaikuModel: "glm-5.3-flash[1M]",
      defaultHaikuModelName: "",
    });

    // v4.0.52 起模型配置统一为多模型列表，旧的 Haiku 固定档输入框（及一键设置）已移除。
    expect(screen.queryByText("Haiku")).toBeNull();
    expect(screen.queryByRole("button", { name: "一键设置" })).toBeNull();
  });

  // 模型显示名现在是模型列表行里的 IME 安全输入框（ImeSafeInput）：CJK 用户经输入法组字
  // 期间，父组件重渲染不能替换平台输入法还占着的标记文本。
  it("keeps model display name composition local until the IME commits", () => {
    const onStackModelRowsChange = vi.fn();
    const { rerender } = renderCopilotForm({
      isCopilotPreset: false,
      usesOAuth: false,
      baseUrl: "https://relay.example",
      apiKey: "sk-test",
      stackModelRows: [
        { rowId: "r1", model: "claude-sonnet", displayName: "Claude Sonnet" },
      ],
      onStackModelRowsChange,
    });
    const displayNameInput = screen.getByDisplayValue("Claude Sonnet");

    fireEvent.compositionStart(displayNameInput);
    fireEvent.change(displayNameInput, { target: { value: "深度求索 V4" } });

    expect(displayNameInput).toHaveValue("深度求索 V4");
    expect(onStackModelRowsChange).not.toHaveBeenCalled();

    rerender(
      <FormShell>
        <ClaudeFormFields
          {...{
            shouldShowApiKey: false,
            apiKey: "",
            onApiKeyChange: vi.fn(),
            category: "custom",
            shouldShowApiKeyLink: false,
            websiteUrl: "",
            isCopilotPreset: false,
            usesOAuth: false,
            isCopilotAuthenticated: false,
            selectedGitHubAccountId: null,
            onGitHubAccountSelect: vi.fn(),
            isCodexOauthPreset: false,
            isCodexOauthAuthenticated: false,
            selectedCodexAccountId: null,
            onCodexAccountSelect: vi.fn(),
            codexFastMode: false,
            onCodexFastModeChange: vi.fn(),
            templateValueEntries: [],
            templateValues: {},
            templatePresetName: "",
            onTemplateValueChange: vi.fn(),
            shouldShowSpeedTest: false,
            baseUrl: "https://relay.example",
            onBaseUrlChange: vi.fn(),
            isEndpointModalOpen: false,
            onEndpointModalToggle: vi.fn(),
            onCustomEndpointsChange: vi.fn(),
            autoSelect: false,
            onAutoSelectChange: vi.fn(),
            showEndpointTools: true,
            shouldShowModelSelector: true,
            claudeModel: "",
            defaultHaikuModel: "",
            defaultHaikuModelName: "",
            defaultSonnetModel: "",
            defaultSonnetModelName: "",
            defaultOpusModel: "",
            defaultOpusModelName: "",
            defaultFableModel: "",
            defaultFableModelName: "",
            subagentModel: "",
            onModelChange: vi.fn(),
            speedTestEndpoints: [],
            apiFormat: "anthropic",
            onApiFormatChange: vi.fn(),
            reasoningEffort: "auto",
            onReasoningEffortChange: vi.fn(),
            apiKeyField: "ANTHROPIC_AUTH_TOKEN",
            onApiKeyFieldChange: vi.fn(),
            isFullUrl: false,
            onFullUrlChange: vi.fn(),
            customUserAgent: "",
            onCustomUserAgentChange: vi.fn(),
            localProxyHeadersOverride: "",
            onLocalProxyHeadersOverrideChange: vi.fn(),
            localProxyBodyOverride: "",
            onLocalProxyBodyOverrideChange: vi.fn(),
            stackModelRows: [
              {
                rowId: "r1",
                model: "claude-sonnet",
                displayName: "Claude Sonnet",
              },
            ],
            onStackModelRowsChange,
          }}
        />
      </FormShell>,
    );
    expect(displayNameInput).toHaveValue("深度求索 V4");

    fireEvent.compositionEnd(displayNameInput, {
      data: "深度求索 V4",
      target: { value: "深度求索 V4" },
    });

    expect(onStackModelRowsChange).toHaveBeenCalledTimes(1);
    const rows = onStackModelRowsChange.mock.calls[0][0] as Array<{
      displayName?: string;
    }>;
    expect(rows[0].displayName).toBe("深度求索 V4");
  });
});

describe("ClaudeFormFields 卡片子代理配置区", () => {
  beforeEach(() => {
    Element.prototype.scrollIntoView = vi.fn();
  });

  const stackRows = [
    { rowId: "r1", model: "m-a", displayName: "Model A" },
    { rowId: "r2", model: "m-b[1m]", oneM: true, displayName: "Model B" },
  ];

  it("stack 与 classic 布局共用同一片段：非官方卡都显示，官方卡不显示", () => {
    const props = {
      category: "third_party" as const,
      isCopilotPreset: false,
      usesOAuth: false,
      stackModelRows: stackRows,
      onStackModelRowsChange: vi.fn(),
      cardSubagentModel: "",
      onCardSubagentModelChange: vi.fn(),
    };
    const { unmount } = renderCopilotForm(props);
    expect(screen.getByText("子代理配置")).toBeInTheDocument();
    unmount();

    const classic = renderCopilotForm({ ...props, variant: "classic" });
    expect(screen.getByText("子代理配置")).toBeInTheDocument();
    classic.unmount();

    // 官方卡不传回调 → 不显示
    renderCopilotForm({ ...props, onCardSubagentModelChange: undefined });
    expect(screen.queryByText("子代理配置")).toBeNull();
  });

  it("子代理模型下拉的选项来自当前卡片模型行，含跟随主模型", async () => {
    const user = userEvent.setup();
    renderCopilotForm({
      category: "third_party",
      isCopilotPreset: false,
      usesOAuth: false,
      stackModelRows: stackRows,
      onStackModelRowsChange: vi.fn(),
      cardSubagentModel: "",
      onCardSubagentModelChange: vi.fn(),
    });

    await user.click(screen.getByRole("combobox", { name: "子代理模型" }));
    expect(
      await screen.findByRole("option", { name: "跟随主模型" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Model A" })).toBeInTheDocument();
    expect(
      screen.getByRole("option", { name: "Model B [1m]" }),
    ).toBeInTheDocument();
  });

  it("JSON 里手写的模型不在列表中时仍保留为当前值", async () => {
    const user = userEvent.setup();
    renderCopilotForm({
      category: "third_party",
      isCopilotPreset: false,
      usesOAuth: false,
      stackModelRows: stackRows,
      onStackModelRowsChange: vi.fn(),
      cardSubagentModel: "custom-model",
      onCardSubagentModelChange: vi.fn(),
    });

    const select = screen.getByRole("combobox", { name: "子代理模型" });
    expect(select).toHaveTextContent("custom-model（不在模型列表中）");
    await user.click(select);
    expect(
      await screen.findByRole("option", {
        name: "custom-model（不在模型列表中）",
      }),
    ).toBeInTheDocument();
  });

  it("两个开关与思考强度回调各自触发", async () => {
    const user = userEvent.setup();
    const onCardSubagentModelForceChange = vi.fn();
    const onCardSubagentDisableForkChange = vi.fn();
    const onCardSubagentReasoningEffortChange = vi.fn();
    renderCopilotForm({
      category: "third_party",
      isCopilotPreset: false,
      usesOAuth: false,
      stackModelRows: stackRows,
      onStackModelRowsChange: vi.fn(),
      cardSubagentModel: "",
      onCardSubagentModelChange: vi.fn(),
      onCardSubagentModelForceChange,
      onCardSubagentDisableForkChange,
      onCardSubagentReasoningEffortChange,
    });

    fireEvent.click(
      screen.getByRole("checkbox", { name: "强制指定子代理模型" }),
    );
    expect(onCardSubagentModelForceChange).toHaveBeenCalledWith(true);
    fireEvent.click(screen.getByRole("checkbox", { name: "禁止 Fork 子代理" }));
    expect(onCardSubagentDisableForkChange).toHaveBeenCalledWith(true);

    await user.click(screen.getByRole("combobox", { name: "子代理思考强度" }));
    await user.click(await screen.findByRole("option", { name: "关闭思考" }));
    expect(onCardSubagentReasoningEffortChange).toHaveBeenCalledWith("off");
  });
});
