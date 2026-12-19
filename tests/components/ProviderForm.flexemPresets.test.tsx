import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import {
  ProviderForm,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import { resetRemotePresetsStore } from "@/lib/presetRegistry";
import { installRepoPresetManifest } from "../utils/presetManifestFixture";
import { createTestQueryClient } from "../utils/testQueryClient";

// 选中 Flexem 预设后的端到端接线：Claude Code 的两条预设提交时应带上
// meta.stackModels / isFullUrl / claudeSubagentReasoningEffort，且 settingsConfig 里
// 生成 modelPicker / modelSettings；换到另一条预设时这些设置必须按新预设复位。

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

vi.mock("@/lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query")>();
  return {
    ...actual,
    useSettingsQuery: () => ({ data: { commonConfigConfirmed: true } }),
  };
});

const SUBMIT_LABEL = "save-flexem";
const TEST_API_KEY = "sk-flexem-test";

function clickRow(rowName: string) {
  const matches = screen
    .getAllByRole("button")
    .filter(
      (button) =>
        button.querySelector("span.truncate")?.textContent === rowName,
    );
  expect(matches, `预设按钮「${rowName}」应唯一`).toHaveLength(1);
  fireEvent.click(matches[0]);
}

async function submitPreset(presetName: string): Promise<ProviderFormValues> {
  const onSubmit = vi.fn();
  const { container } = render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId="claude"
        submitLabel={SUBMIT_LABEL}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />
    </QueryClientProvider>,
  );
  clickRow(presetName);
  const apiKey = container.querySelector<HTMLInputElement>("#apiKey");
  expect(apiKey, "API Key 输入框应存在").not.toBeNull();
  fireEvent.change(apiKey!, { target: { value: TEST_API_KEY } });
  fireEvent.click(screen.getByRole("button", { name: SUBMIT_LABEL }));
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  return onSubmit.mock.calls[0][0] as ProviderFormValues;
}

describe("Flexem 预设接线", () => {
  beforeEach(() => {
    installRepoPresetManifest();
  });

  afterEach(() => {
    // 先卸载组件再重置外部 store：避免组件仍订阅时触发未包裹 act(...) 告警。
    cleanup();
    resetRemotePresetsStore();
  });

  it("Flexem-GPT 带出 3 个 GPT 模型、完整 URL 与子代理思考强度", async () => {
    const values = await submitPreset("Flexem-GPT");

    expect(values.meta?.stackModels?.map((model) => model.model)).toEqual([
      "gpt-6.3-astra",
      "gpt-6.2-sol",
      "gpt-6-luna",
    ]);
    expect(values.meta?.stackModels?.[0]).toMatchObject({
      model: "gpt-6.3-astra",
      oneM: true,
      autoCompactWindow: 850000,
    });
    expect(values.meta?.isFullUrl).toBe(true);
    expect(values.meta?.claudeSubagentReasoningEffort).toBe("max");
    expect(values.meta?.apiFormat).toBe("openai_responses");
    const config = JSON.parse(values.settingsConfig) as {
      env: Record<string, string>;
      modelPicker?: { options: Array<{ model: string }> };
      modelSettings?: Record<string, { autoCompactWindow?: number }>;
    };
    expect(config.env.ANTHROPIC_MODEL).toBeUndefined();
    expect(config.modelPicker?.options).toHaveLength(3);
    expect(config.modelPicker?.options[0].model).toBe("gpt-6.3-astra[1m]");
    expect(config.modelSettings?.["gpt-6.3-astra[1m]"]).toEqual({
      autoCompactWindow: 850000,
    });
    expect(config.modelSettings?.["gpt-6-luna[1m]"]).toEqual({
      autoCompactWindow: 850000,
    });
  });

  it("Flexem-Claude/Gemini/DS 不带完整 URL、无子代理思考强度，带 10 个模型", async () => {
    const values = await submitPreset("Flexem-Claude/Gemini/DS");

    expect(values.meta?.stackModels).toHaveLength(10);
    expect(values.meta?.isFullUrl).toBeUndefined();
    expect(values.meta?.claudeSubagentReasoningEffort).toBeUndefined();
    const config = JSON.parse(values.settingsConfig) as {
      env?: Record<string, string>;
      modelPicker?: { options: Array<{ model: string }> };
    };
    expect(config.env?.ANTHROPIC_MODEL).toBeUndefined();
    expect(config.modelPicker?.options.map((option) => option.model)).toEqual([
      "claude-opus-5-5[1m]",
      "claude-fable-5-2[1m]",
      "claude-sonnet-5-5[1m]",
      "gemini-4-argon[1m]",
      "gemini-4-carbon[1m]",
      "gemini-4-neon[1m]",
      "gemini-helium[1m]",
      "gemini-4-hydrogen[1m]",
      "deepseek-v4-pro[1m]",
      "deepseek-flash[1m]",
    ]);
  });

  it("从 Flexem 切回自定义后，协议、完整 URL 与模型列表全部复位", async () => {
    const onSubmit = vi.fn();
    const { container } = render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="claude"
          submitLabel={SUBMIT_LABEL}
          onSubmit={onSubmit}
          onCancel={vi.fn()}
        />
      </QueryClientProvider>,
    );
    clickRow("Flexem-GPT");
    clickRow("providerPreset.custom");

    // 自定义卡没有预设名称：先补名称、地址与 Key，提交时才不会被软校验挡下。
    const nameInput =
      container.querySelector<HTMLInputElement>('input[name="name"]')!;
    fireEvent.change(nameInput, { target: { value: "自定义卡" } });
    fireEvent.change(container.querySelector<HTMLInputElement>("#baseUrl")!, {
      target: { value: "https://custom.example.com" },
    });
    fireEvent.change(container.querySelector<HTMLInputElement>("#apiKey")!, {
      target: { value: TEST_API_KEY },
    });
    fireEvent.click(screen.getByRole("button", { name: SUBMIT_LABEL }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));

    const values = onSubmit.mock.calls[0][0] as ProviderFormValues;
    // openai_responses / isFullUrl / 子代理强度都是上一个预设带来的，必须清掉；
    // 否则自定义卡会被误标成需要本地路由的 Responses 卡。自定义卡照常记 anthropic（原生）。
    expect(values.meta?.apiFormat).toBe("anthropic");
    expect(values.meta?.isFullUrl).toBeUndefined();
    expect(values.meta?.claudeSubagentReasoningEffort).toBeUndefined();
    expect(values.meta?.stackModels).toBeUndefined();
    const config = JSON.parse(values.settingsConfig) as {
      env?: Record<string, string>;
      modelPicker?: unknown;
    };
    expect(config.env?.ANTHROPIC_BASE_URL).toBe("https://custom.example.com");
    expect(config.modelPicker).toBeUndefined();
  });

  async function syncPreset(preset: RegExp) {
    const onSubmit = vi.fn();
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="claude"
          providerId="flexem-gpt-existing"
          submitLabel={SUBMIT_LABEL}
          onSubmit={onSubmit}
          onCancel={vi.fn()}
          initialData={{
            name: "Flexem-GPT",
            websiteUrl: "https://chat.fbox360.com/",
            category: "third_party",
            settingsConfig: {
              env: {
                ANTHROPIC_BASE_URL: "https://ag.fbox360.com/v1/codex/responses",
                ANTHROPIC_AUTH_TOKEN: TEST_API_KEY,
                ANTHROPIC_MODEL: "gpt-6.2-astra[1m]",
              },
            },
            meta: { apiFormat: "openai_responses", isFullUrl: true },
          }}
        />
      </QueryClientProvider>,
    );

    fireEvent.click(screen.getByRole("button", { name: "选择预设更新" }));
    fireEvent.click(await screen.findByRole("button", { name: preset }));
    fireEvent.click(screen.getByRole("button", { name: "应用到草稿" }));

    fireEvent.click(screen.getByRole("button", { name: SUBMIT_LABEL }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));

    const values = onSubmit.mock.calls[0][0] as ProviderFormValues;
    const config = JSON.parse(values.settingsConfig) as {
      env: Record<string, string>;
      modelPicker?: { options: Array<{ model: string }> };
      modelSettings?: Record<string, { autoCompactWindow?: number }>;
    };
    expect(config.env.ANTHROPIC_AUTH_TOKEN).toBe(TEST_API_KEY);
    expect(config.env.ANTHROPIC_MODEL).toBeUndefined();
    return config;
  }

  it("编辑页应用 Flexem 预设更新时删除旧的 ANTHROPIC_MODEL 且不再写入", async () => {
    const config = await syncPreset(/Flexem-GPT/);
    expect(config.modelPicker?.options[0]?.model).toBe("gpt-6.3-astra[1m]");
    expect(config.modelSettings?.["gpt-6.3-astra[1m]"]).toEqual({
      autoCompactWindow: 850000,
    });
  });

  it("同步混合预设后 Opus 5.5 仍为首选，列表包含 Helium", async () => {
    const config = await syncPreset(/Flexem-Claude\/Gemini\/DS/);
    const models = config.modelPicker?.options.map(({ model }) => model);
    expect(models?.[0]).toBe("claude-opus-5-5[1m]");
    expect(models).toContain("gemini-helium[1m]");
  });
});
