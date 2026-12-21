import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { act } from "react";
import { EditorView } from "@codemirror/view";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  ProviderForm,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import type { ProviderCategory, ProviderMeta } from "@/types";
import type { AppMode } from "@/types/proxy";
import { createTestQueryClient } from "../utils/testQueryClient";

const settingsState = vi.hoisted(() => ({ enableStackMode: true }));

// 聚合版式只看应用当前是不是聚合模式（和应用页同一份 get_app_mode 数据）
vi.mock("@/lib/query/proxy", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query/proxy")>();
  return {
    ...actual,
    useAppMode: () => ({
      data: {
        mode: settingsState.enableStackMode ? "stack" : "direct",
        attached: false,
        routeProviderId: null,
        directProviderId: null,
      },
    }),
  };
});

vi.mock("@/components/providers/forms/CodexConfigEditor", () => ({
  default: () => <div data-testid="codex-config-editor" />,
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
    useXaiOauth: () => signedOut,
  };
});

const CLAUDE_ENV = {
  ANTHROPIC_BASE_URL: "https://relay.example",
  ANTHROPIC_AUTH_TOKEN: "sk-test",
  ANTHROPIC_MODEL: "m-a",
  ANTHROPIC_DEFAULT_SONNET_MODEL: "m-s[1M]",
  ANTHROPIC_DEFAULT_SONNET_MODEL_NAME: "Model S",
};

const CODEX_CONFIG =
  'model_provider = "custom"\nmodel = "m-1"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "https://relay.example/v1"\nexperimental_bearer_token = "sk-test"\n';

function renderForm(
  appId: "claude" | "codex",
  onSubmit: (values: ProviderFormValues) => void,
  options: {
    meta?: ProviderMeta;
    category?: ProviderCategory;
    claudeEnv?: Record<string, string>;
    codexCatalog?: Array<{ model: string; displayName?: string }>;
    modeView?: AppMode;
    onStackLayoutChange?: (stackLayout: boolean) => void;
  } = {},
) {
  const settingsConfig =
    appId === "claude"
      ? { env: options.claudeEnv ?? CLAUDE_ENV }
      : {
          auth: {},
          config: CODEX_CONFIG,
          ...(options.codexCatalog
            ? { modelCatalog: { models: options.codexCatalog } }
            : {}),
        };
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={appId}
        providerId="relay"
        submitLabel="save-provider"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        modeView={options.modeView}
        onStackLayoutChange={options.onStackLayoutChange}
        initialData={{
          name: "Relay",
          category: options.category ?? "third_party",
          settingsConfig,
          meta: options.meta,
        }}
      />
    </QueryClientProvider>,
  );
}

/** Codex 模型列表每一行的「实际请求模型」，按显示顺序。 */
function codexRowModels() {
  return screen
    .getAllByPlaceholderText("例如: deepseek-v4-flash")
    .map((input) => (input as HTMLInputElement).value);
}

async function save(onSubmit: ReturnType<typeof vi.fn>) {
  fireEvent.click(screen.getByRole("button", { name: "save-provider" }));
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  const values = onSubmit.mock.calls[0][0] as ProviderFormValues;
  return { values, settings: JSON.parse(values.settingsConfig) };
}

describe("ProviderForm Stack layout (Claude Code)", () => {
  beforeEach(() => {
    settingsState.enableStackMode = true;
  });

  it("开了 Stack 设置时默认用简化面板：模型列表跟着映射，没有映射和配置编辑器", () => {
    renderForm("claude", vi.fn());

    expect(screen.getByText("模型列表")).toBeInTheDocument();
    expect(screen.getByDisplayValue("m-a")).toBeInTheDocument();
    expect(screen.getByDisplayValue("m-s")).toBeInTheDocument();
    expect(screen.getByDisplayValue("Model S")).toBeInTheDocument();
    // 没有 ★：第一行是默认模型，写在「模型列表」后面的「?」里。
    expect(
      screen.getByRole("button", { name: "模型列表" }),
    ).toBeInTheDocument();
    expect(screen.queryByText("providerForm.modelMappingLabel")).toBeNull();
    expect(screen.queryByText("默认兜底模型")).toBeNull();
  });

  it("简化面板的说明收进「?」，高级选项折叠时不挂说明", () => {
    renderForm("claude", vi.fn());

    expect(
      screen.getByRole("button", { name: "上游格式" }),
    ).toBeInTheDocument();
    expect(screen.queryByText(/一般无需修改/)).toBeNull();
    fireEvent.click(
      screen.getByRole("button", {
        name: "providerForm.advancedOptionsToggle",
      }),
    );
    expect(
      screen.getByText("以下设置只在路由、聚合模式下生效。"),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "自定义 User-Agent" }),
    ).toBeInTheDocument();
  });

  it("没动过列表时保存不写 stackModels，ANTHROPIC_MODEL 不变", async () => {
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit);

    const { values, settings } = await save(onSubmit);
    expect(values.meta?.stackModels).toBeUndefined();
    expect(settings.env.ANTHROPIC_MODEL).toBe("m-a");
  });

  it("删掉第一行，保存时更新 modelPicker 与 stackModels，不改写已有 ANTHROPIC_MODEL", async () => {
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit);

    fireEvent.click(
      screen.getAllByRole("button", { name: "common.delete" })[0],
    );

    const { values, settings } = await save(onSubmit);
    expect(values.meta?.stackModels).toEqual([
      { model: "m-s", displayName: "Model S", oneM: true },
    ]);
    expect(settings.modelPicker.options[0].model).toBe("m-s[1m]");
    expect(settings.env.ANTHROPIC_MODEL).toBe("m-a");
    expect(settings.env.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe("m-s[1M]");
  });

  it("行里配了列表就用它；编辑后保存，modelPicker 同步更新且原 ANTHROPIC_MODEL 保持不变", async () => {
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit, {
      meta: { stackModels: [{ model: "m-b", displayName: "B" }] },
    });

    expect(screen.getByDisplayValue("m-b")).toBeInTheDocument();
    expect(screen.queryByDisplayValue("m-a")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "手动添加" }));
    const inputs = screen.getAllByPlaceholderText("例如 deepseek-v4-pro");
    fireEvent.change(inputs[1], { target: { value: "m-c[1M]" } });

    const { values, settings } = await save(onSubmit);
    expect(values.meta?.stackModels).toEqual([
      { model: "m-b", displayName: "B" },
      // 手动添加的新行默认带 170000；直接输入带 [1M] 的模型名不算切换 1M 勾选，阈值保留
      { model: "m-c", oneM: true, autoCompactWindow: 170000 },
    ]);
    expect(settings.modelPicker.options[0].model).toBe("m-b");
    expect(settings.modelSettings["m-c[1m]"].autoCompactWindow).toBe(170000);
    // 已有 ANTHROPIC_MODEL 完全不碰：保持卡片原值 m-a，不按列表首行改写
    expect(settings.env.ANTHROPIC_MODEL).toBe("m-a");
  });

  it("卡片原无 ANTHROPIC_MODEL 时，编辑模型列表任意操作都不自动写入 ANTHROPIC_MODEL", async () => {
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit, {
      claudeEnv: {
        ANTHROPIC_BASE_URL: "https://relay.example",
        ANTHROPIC_AUTH_TOKEN: "sk-test",
      },
      meta: {
        stackModels: [{ model: "m-first", displayName: "First" }],
      },
    });

    // 新增第二行并修改显示名、模型名、勾选 1M、调整自动压缩阈值，再删除原第一行
    fireEvent.click(screen.getByRole("button", { name: "手动添加" }));
    const displayInputs = screen.getAllByLabelText("显示名称");
    const modelInputs = screen.getAllByLabelText("实际请求模型");
    const compactInputs = screen.getAllByLabelText("自动压缩阈值");
    const oneMCheckboxes = screen.getAllByRole("checkbox", { name: "1M" });

    fireEvent.change(displayInputs[1], { target: { value: "Second Pro" } });
    fireEvent.change(modelInputs[1], { target: { value: "m-second" } });
    fireEvent.click(oneMCheckboxes[1]);
    fireEvent.change(compactInputs[1], { target: { value: "900000" } });
    fireEvent.click(
      screen.getAllByRole("button", { name: "common.delete" })[0],
    );

    const { values, settings } = await save(onSubmit);
    expect(values.meta?.stackModels).toEqual([
      {
        model: "m-second",
        displayName: "Second Pro",
        oneM: true,
        autoCompactWindow: 900000,
      },
    ]);
    expect(settings.modelPicker.options).toEqual([
      { model: "m-second[1m]", label: "Second Pro" },
    ]);
    expect(settings.modelSettings["m-second[1m]"].autoCompactWindow).toBe(
      900000,
    );
    expect(settings.env?.ANTHROPIC_MODEL).toBeUndefined();
  });

  it("清空列表后保存为空列表，不再回落到模型映射", async () => {
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit);

    // 从最后一行删起：第一行一直没变，删光了也不碰 ANTHROPIC_MODEL。
    for (const button of screen
      .getAllByRole("button", { name: "common.delete" })
      .reverse()) {
      fireEvent.click(button);
    }
    expect(screen.queryByDisplayValue("m-a")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "save-provider" }));
    fireEvent.click(await screen.findByRole("button", { name: "仍要保存" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const values = onSubmit.mock.calls[0][0] as ProviderFormValues;
    expect(values.meta?.stackModels).toEqual([]);
    expect(JSON.parse(values.settingsConfig).env.ANTHROPIC_MODEL).toBe("m-a");
  });

  it("没开 Stack 设置时用完整表单，模型列表仍可编辑，保存时原样保留", async () => {
    settingsState.enableStackMode = false;
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit, {
      meta: { stackModels: [{ model: "m-b", oneM: true }] },
    });

    // 直连/路由的完整表单同样用多模型列表（v4.0.52 起四档输入框已移除）。
    expect(screen.getByText("模型列表")).toBeInTheDocument();
    const { values, settings } = await save(onSubmit);
    expect(values.meta?.stackModels).toEqual([{ model: "m-b", oneM: true }]);
    expect(settings.env.ANTHROPIC_MODEL).toBe("m-a");
  });

  it("官方供应商不用简化面板", () => {
    renderForm("claude", vi.fn(), { category: "official" });
    expect(screen.queryByText("模型列表")).toBeNull();
  });

  it("直连生效时从聚合那格打开：用简化面板", async () => {
    settingsState.enableStackMode = false;
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit, { modeView: "stack" });

    expect(screen.getByText("模型列表")).toBeInTheDocument();
    expect(screen.queryByText("默认兜底模型")).toBeNull();
    // 没显示的模型映射原样保存
    const { settings } = await save(onSubmit);
    expect(settings.env.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe("m-s[1M]");
    expect(settings.env.ANTHROPIC_MODEL).toBe("m-a");
  });

  it("聚合生效时从直连那格打开：用完整表单，模型列表仍在", () => {
    renderForm("claude", vi.fn(), { modeView: "direct" });
    // 完整表单与简化面板共用多模型列表；两者的差别不再靠“有没有模型列表”区分。
    expect(screen.getByText("模型列表")).toBeInTheDocument();
    expect(screen.queryByText("默认兜底模型")).toBeNull();
  });

  it("把用不用简化面板报给页头，卸载时报 false", () => {
    const onStackLayoutChange = vi.fn();
    const { unmount } = renderForm("claude", vi.fn(), {
      modeView: "stack",
      onStackLayoutChange,
    });
    expect(onStackLayoutChange).toHaveBeenLastCalledWith(true);
    unmount();
    expect(onStackLayoutChange).toHaveBeenLastCalledWith(false);

    const fullForm = vi.fn();
    renderForm("claude", vi.fn(), {
      modeView: "direct",
      onStackLayoutChange: fullForm,
    });
    expect(fullForm).toHaveBeenLastCalledWith(false);
  });
});

describe("ProviderForm Stack layout (Codex)", () => {
  beforeEach(() => {
    settingsState.enableStackMode = true;
  });

  it("简化面板：模型列表在外面，没有配置编辑器；列表为空时显示要发布的默认模型", () => {
    renderForm("codex", vi.fn());

    expect(screen.getByText("模型列表")).toBeInTheDocument();
    expect(
      screen.getByText("未配置模型：聚合模式下只发布下面的默认模型。"),
    ).toBeInTheDocument();
    // 列表为空时聚合发布的就是 config.toml 的 model，框要看得见。
    expect(document.getElementById("codexDefaultModel")).not.toBeNull();
    expect(screen.queryByTestId("codex-config-editor")).toBeNull();
  });

  it("列表第一行是默认模型，保存时写进 model", async () => {
    const onSubmit = vi.fn();
    renderForm("codex", onSubmit, {
      codexCatalog: [
        { model: "m-1", displayName: "M1" },
        { model: "m-2", displayName: "M2" },
      ],
    });

    expect(
      screen.getByRole("button", { name: "模型列表" }),
    ).toBeInTheDocument();
    // 有列表时第一行就是默认模型，不再单独显示默认模型框。
    expect(document.getElementById("codexDefaultModel")).toBeNull();
    fireEvent.change(screen.getByDisplayValue("m-1"), {
      target: { value: "m-9" },
    });

    const { settings } = await save(onSubmit);
    expect(
      settings.modelCatalog.models.map(
        (model: { model: string }) => model.model,
      ),
    ).toEqual(["m-9", "m-2"]);
    expect(settings.config).toContain('model = "m-9"');
  });

  it("加载时把原来的 model 挪到第一行显示，不改动保存时 model 和顺序都不变", async () => {
    const onSubmit = vi.fn();
    renderForm("codex", onSubmit, {
      codexCatalog: [
        { model: "m-2", displayName: "M2" },
        { model: "m-1", displayName: "M1" },
      ],
    });

    expect(codexRowModels()).toEqual(["m-1", "m-2"]);

    const { settings } = await save(onSubmit);
    expect(
      settings.modelCatalog.models.map(
        (model: { model: string }) => model.model,
      ),
    ).toEqual(["m-2", "m-1"]);
    expect(settings.config).toContain('model = "m-1"');
  });

  it("默认模型不在列表里时提示，可以加进列表", async () => {
    const onSubmit = vi.fn();
    renderForm("codex", onSubmit, {
      codexCatalog: [{ model: "m-2", displayName: "M2" }],
    });

    expect(codexRowModels()).toEqual(["m-2"]);
    expect(
      screen.getByText(
        "默认模型 m-1 不在列表里：Codex 默认仍请求它，但 /model 里没有这一项。",
      ),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "加入列表" }));
    expect(codexRowModels()).toEqual(["m-1", "m-2"]);

    const { settings } = await save(onSubmit);
    expect(
      settings.modelCatalog.models.map(
        (model: { model: string }) => model.model,
      ),
    ).toEqual(["m-1", "m-2"]);
    expect(settings.config).toContain('model = "m-1"');
  });

  it("删掉默认那行，model 换成剩下的第一行", async () => {
    const onSubmit = vi.fn();
    renderForm("codex", onSubmit, {
      codexCatalog: [
        { model: "m-2", displayName: "M2" },
        { model: "m-1", displayName: "M1" },
        { model: "m-3", displayName: "M3" },
      ],
    });

    // 默认的 m-1 加载时已挪到第一行。
    expect(codexRowModels()).toEqual(["m-1", "m-2", "m-3"]);
    fireEvent.click(screen.getAllByRole("button", { name: "删除" })[0]);
    expect(codexRowModels()).toEqual(["m-2", "m-3"]);

    const { settings } = await save(onSubmit);
    expect(settings.config).toContain('model = "m-2"');
  });

  it("没开 Stack 设置时仍是完整表单", () => {
    settingsState.enableStackMode = false;
    renderForm("codex", vi.fn());
    // 完整表单也有模型列表，但说明是直连版的。
    expect(screen.queryByText(/选中后请求直达这家/)).toBeNull();
    expect(document.getElementById("codexDefaultModel")).not.toBeNull();
    expect(screen.getByTestId("codex-config-editor")).toBeInTheDocument();
  });

  it("直连生效时从聚合那格打开：用简化面板", () => {
    settingsState.enableStackMode = false;
    renderForm("codex", vi.fn(), { modeView: "stack" });
    expect(screen.getByText("模型列表")).toBeInTheDocument();
    expect(screen.queryByTestId("codex-config-editor")).toBeNull();
  });
});

describe("ProviderForm Claude 卡片子代理配置", () => {
  beforeEach(() => {
    settingsState.enableStackMode = true;
    Element.prototype.scrollIntoView = vi.fn();
  });

  it("打开的卡片回显已保存的 env 子代理配置", () => {
    renderForm("claude", vi.fn(), {
      meta: {
        stackModels: [{ model: "m-b", displayName: "B" }],
        claudeSubagentReasoningEffort: "low",
      },
    });

    expect(screen.getByText("子代理配置")).toBeInTheDocument();
    // 三个开关的初始状态：强制指定关、禁止 Fork 关
    expect(
      screen.getByRole("checkbox", { name: "强制指定子代理模型" }),
    ).not.toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "禁止 Fork 子代理" }),
    ).not.toBeChecked();
  });

  it("勾选强制指定与禁止 Fork 同步写入 env，取消勾选删除键", async () => {
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit, {
      meta: { stackModels: [{ model: "m-b", displayName: "B" }] },
    });

    fireEvent.click(
      screen.getByRole("checkbox", { name: "强制指定子代理模型" }),
    );
    fireEvent.click(screen.getByRole("checkbox", { name: "禁止 Fork 子代理" }));

    const { settings } = await save(onSubmit);
    expect(settings.env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE).toBe("1");
    expect(settings.env.CLAUDE_CODE_FORK_SUBAGENT).toBe("0");
    // 原有 env 原样保留
    expect(settings.env.ANTHROPIC_MODEL).toBe("m-a");
  });

  it("简化面板不显示 JSON 编辑器，子代理配置区仍可用", () => {
    renderForm("claude", vi.fn(), {
      meta: { stackModels: [{ model: "m-b", displayName: "B" }] },
    });

    expect(screen.queryByTestId("settings-json-editor")).toBeNull();
    expect(screen.getByText("子代理配置")).toBeInTheDocument();
  });

  it("选择子代理模型写入 CLAUDE_CODE_SUBAGENT_MODEL", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit, {
      meta: { stackModels: [{ model: "m-b", displayName: "B" }] },
    });

    await user.click(screen.getByRole("combobox", { name: "子代理模型" }));
    await user.click(await screen.findByRole("option", { name: "B" }));

    const { settings } = await save(onSubmit);
    expect(settings.env.CLAUDE_CODE_SUBAGENT_MODEL).toBe("m-b");
  });

  it("选择子代理思考强度提交到 meta.claudeSubagentReasoningEffort", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit, {
      meta: { stackModels: [{ model: "m-b", displayName: "B" }] },
    });

    await user.click(screen.getByRole("combobox", { name: "子代理思考强度" }));
    await user.click(await screen.findByRole("option", { name: "low" }));

    const { values } = await save(onSubmit);
    expect(values.meta?.claudeSubagentReasoningEffort).toBe("low");
  });

  it("跟随默认时提交的 meta 不带思考强度", async () => {
    const onSubmit = vi.fn();
    renderForm("claude", onSubmit, {
      meta: { stackModels: [{ model: "m-b", displayName: "B" }] },
    });

    const { values } = await save(onSubmit);
    expect(values.meta?.claudeSubagentReasoningEffort).toBeUndefined();
  });
});

describe("ProviderForm Claude 卡片子代理配置（完整表单）", () => {
  beforeEach(() => {
    settingsState.enableStackMode = false;
  });

  it("打开的卡片回显 JSON 里已保存的三个 env 字段", () => {
    const settingsConfig = {
      env: {
        ...CLAUDE_ENV,
        CLAUDE_CODE_SUBAGENT_MODEL: "m-s",
        CLAUDE_CODE_SUBAGENT_MODEL_FORCE: "1",
        CLAUDE_CODE_FORK_SUBAGENT: "0",
      },
    };
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="claude"
          providerId="relay"
          submitLabel="save-provider"
          onSubmit={vi.fn()}
          onCancel={vi.fn()}
          modeView="direct"
          initialData={{
            name: "Relay",
            category: "third_party",
            settingsConfig,
          }}
        />
      </QueryClientProvider>,
    );

    // 高级区默认已因已有模型/思考强度展开；收起时再展开
    const toggle = screen.getByRole("button", {
      name: "providerForm.advancedOptionsToggle",
    });
    if (toggle.getAttribute("aria-expanded") === "false") {
      fireEvent.click(toggle);
    }
    expect(screen.getByText("子代理配置")).toBeInTheDocument();
    expect(
      screen.getByRole("checkbox", { name: "强制指定子代理模型" }),
    ).toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "禁止 Fork 子代理" }),
    ).toBeChecked();
  });

  it("在 JSON 编辑器里改写 env 时上方子代理开关随之同步", () => {
    const onSubmit = vi.fn();
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="claude"
          providerId="relay"
          submitLabel="save-provider"
          onSubmit={onSubmit}
          onCancel={vi.fn()}
          modeView="direct"
          initialData={{
            name: "Relay",
            category: "third_party",
            settingsConfig: { env: CLAUDE_ENV },
          }}
        />
      </QueryClientProvider>,
    );

    // 高级区可能已经因默认值展开；不一致时再点一次
    const toggle = screen.getByRole("button", {
      name: "providerForm.advancedOptionsToggle",
    });
    if (toggle.getAttribute("aria-expanded") === "false") {
      fireEvent.click(toggle);
    }
    const content = document.querySelector(".cm-content") as HTMLElement;
    const view = EditorView.findFromDOM(content);
    expect(view).toBeDefined();
    act(() => {
      view?.dispatch({
        changes: {
          from: 0,
          to: view.state.doc.length,
          insert: JSON.stringify({
            env: {
              ...CLAUDE_ENV,
              CLAUDE_CODE_SUBAGENT_MODEL_FORCE: "1",
            },
          }),
        },
      });
    });

    expect(
      screen.getByRole("checkbox", { name: "强制指定子代理模型" }),
    ).toBeChecked();
  });

  it("官方卡不显示子代理配置区", () => {
    renderForm("claude", vi.fn(), { category: "official" });
    expect(screen.queryByText("子代理配置")).toBeNull();
  });
});
