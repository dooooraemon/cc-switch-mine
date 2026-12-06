import { fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useForm } from "react-hook-form";
import type { PropsWithChildren } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderWithQueryClient as render } from "../utils/testQueryClient";
import {
  ClaudeStackModelsField,
  DEFAULT_AUTO_COMPACT_WINDOW,
  DEFAULT_ONE_M_AUTO_COMPACT_WINDOW,
  createClaudeStackModelRow,
  defaultAutoCompactWindow,
  resolveAutoCompactWindowOnOneMToggle,
} from "@/components/providers/forms/ClaudeStackModelsField";
import { Form } from "@/components/ui/form";
import type { ClaudeStackModelRow } from "@/components/providers/forms/ClaudeStackModelsField";

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
});

/** 渲染一个受控的字段：onRowsChange 直接写回 state，模拟 ProviderForm。 */
function renderField(initialRows: ClaudeStackModelRow[]) {
  const onRowsChange = vi.fn();
  const view = render(
    <FormShell>
      <ClaudeStackModelsField
        rows={initialRows}
        onRowsChange={onRowsChange}
        fetchedModels={[
          { id: "glm-5.2", ownedBy: null },
          { id: "kimi-k3", ownedBy: null },
          { id: "minimax-m3", ownedBy: null },
        ]}
        onFetchModels={vi.fn()}
        isFetchingModels={false}
      />
    </FormShell>,
  );
  return { ...view, onRowsChange };
}

function latestRows(onRowsChange: ReturnType<typeof vi.fn>) {
  return onRowsChange.mock.calls.at(-1)?.[0] as ClaudeStackModelRow[];
}

const autoCompactInputs = () =>
  screen.getAllByRole("spinbutton", { name: "自动压缩阈值" });

const oneMCheckboxes = () => screen.getAllByRole("checkbox", { name: "1M" });

describe("自动压缩阈值默认值纯函数", () => {
  it("默认阈值常量和 defaultAutoCompactWindow 与 1M 对应", () => {
    expect(DEFAULT_AUTO_COMPACT_WINDOW).toBe(170000);
    expect(DEFAULT_ONE_M_AUTO_COMPACT_WINDOW).toBe(850000);
    expect(defaultAutoCompactWindow(false)).toBe(170000);
    expect(defaultAutoCompactWindow(true)).toBe(850000);
  });

  it("current 为空或等于任一档默认值时切到目标档默认值", () => {
    expect(resolveAutoCompactWindowOnOneMToggle(undefined, true)).toBe(850000);
    expect(resolveAutoCompactWindowOnOneMToggle(undefined, false)).toBe(170000);
    expect(resolveAutoCompactWindowOnOneMToggle(170000, true)).toBe(850000);
    expect(resolveAutoCompactWindowOnOneMToggle(850000, false)).toBe(170000);
  });

  it("用户自定义整数不被覆盖", () => {
    expect(resolveAutoCompactWindowOnOneMToggle(250000, true)).toBe(250000);
    expect(resolveAutoCompactWindowOnOneMToggle(250000, false)).toBe(250000);
  });
});

describe("ClaudeStackModelsField 自动压缩阈值", () => {
  it("输入框 step 为 1，任意正整数都能输入", () => {
    const first = createClaudeStackModelRow({
      model: "glm-5.2",
      autoCompactWindow: 170000,
    });
    const { onRowsChange } = renderField([first]);

    const input = autoCompactInputs()[0] as HTMLInputElement;
    expect(input).toHaveAttribute("step", "1");
    expect(input).toHaveAttribute("min", "1");
    // HTML5 校验不再只允许 1 + 1000k
    expect(input.checkValidity()).toBe(true);

    fireEvent.change(input, { target: { value: "123456" } });
    expect(input.checkValidity()).toBe(true);
    expect(latestRows(onRowsChange)[0].autoCompactWindow).toBe(123456);
  });

  it("留空表示不配置", () => {
    const first = createClaudeStackModelRow({
      model: "glm-5.2",
      autoCompactWindow: 170000,
    });
    const { onRowsChange } = renderField([first]);

    fireEvent.change(autoCompactInputs()[0], { target: { value: "" } });
    expect(latestRows(onRowsChange)[0].autoCompactWindow).toBeUndefined();
  });

  it("手动添加新行默认填 170000", () => {
    const first = createClaudeStackModelRow({ model: "glm-5.2" });
    const { onRowsChange } = renderField([first]);

    fireEvent.click(screen.getByRole("button", { name: "手动添加" }));
    const rows = latestRows(onRowsChange);
    expect(rows).toHaveLength(2);
    expect(rows[1]).toMatchObject({
      model: "",
      autoCompactWindow: DEFAULT_AUTO_COMPACT_WINDOW,
    });
  });

  it("批量勾选新增模型：带 [1m] 的填 850000，其余填 170000", async () => {
    const user = userEvent.setup();
    const first = createClaudeStackModelRow({
      model: "glm-5.2",
      autoCompactWindow: 111,
    });
    const { onRowsChange } = renderField([first]);

    await user.click(
      screen.getByRole("button", { name: "providerForm.modelPicker.title" }),
    );
    await user.click(screen.getByRole("checkbox", { name: "kimi-k3" }));
    await user.click(screen.getByRole("checkbox", { name: "minimax-m3" }));
    await user.click(
      screen.getByRole("button", { name: "providerForm.modelPicker.apply" }),
    );

    const rows = latestRows(onRowsChange);
    const kimi = rows.find((row) => row.model.startsWith("kimi-k3"));
    const minimax = rows.find((row) => row.model === "minimax-m3");
    // 上游列表里的模型 ID 不带 [1m] 标记，按未勾 1M 填 170000
    expect(kimi?.model).toBe("kimi-k3");
    expect(kimi?.autoCompactWindow).toBe(DEFAULT_AUTO_COMPACT_WINDOW);
    expect(minimax?.autoCompactWindow).toBe(DEFAULT_AUTO_COMPACT_WINDOW);
    // 已有行原样保留
    expect(rows[0].autoCompactWindow).toBe(111);
  });

  it("批量勾选时上游 ID 自带 [1M] 的按 1M 档填 850000", async () => {
    const user = userEvent.setup();
    const onRowsChange = vi.fn();
    render(
      <FormShell>
        <ClaudeStackModelsField
          rows={[createClaudeStackModelRow({ model: "glm-5.2" })]}
          onRowsChange={onRowsChange}
          fetchedModels={[
            { id: "glm-5.2", ownedBy: null },
            { id: "kimi-k3[1M]", ownedBy: null },
          ]}
          onFetchModels={vi.fn()}
          isFetchingModels={false}
        />
      </FormShell>,
    );

    await user.click(
      screen.getByRole("button", { name: "providerForm.modelPicker.title" }),
    );
    await user.click(screen.getByRole("checkbox", { name: "kimi-k3[1M]" }));
    await user.click(
      screen.getByRole("button", { name: "providerForm.modelPicker.apply" }),
    );

    const kimi = latestRows(onRowsChange).find((row) =>
      row.model.startsWith("kimi-k3"),
    );
    expect(kimi?.autoCompactWindow).toBe(DEFAULT_ONE_M_AUTO_COMPACT_WINDOW);
  });

  it("勾选 1M 把 170000 切为 850000，取消切回 170000", () => {
    const first = createClaudeStackModelRow({
      model: "glm-5.2",
      autoCompactWindow: DEFAULT_AUTO_COMPACT_WINDOW,
    });
    const { onRowsChange, rerender } = renderField([first]);

    fireEvent.click(oneMCheckboxes()[0]);
    let rows = latestRows(onRowsChange);
    expect(rows[0]).toMatchObject({
      model: "glm-5.2",
      oneM: true,
      autoCompactWindow: DEFAULT_ONE_M_AUTO_COMPACT_WINDOW,
    });

    // 模拟受控回写
    rerender(
      <FormShell>
        <ClaudeStackModelsField
          rows={rows}
          onRowsChange={onRowsChange}
          fetchedModels={[]}
          onFetchModels={vi.fn()}
          isFetchingModels={false}
        />
      </FormShell>,
    );
    fireEvent.click(oneMCheckboxes()[0]);
    rows = latestRows(onRowsChange);
    expect(rows[0]).toMatchObject({
      model: "glm-5.2",
      oneM: false,
      autoCompactWindow: DEFAULT_AUTO_COMPACT_WINDOW,
    });
  });

  it("用户自定义阈值后切换 1M 不被覆盖", () => {
    const first = createClaudeStackModelRow({
      model: "glm-5.2",
      autoCompactWindow: 250000,
    });
    const { onRowsChange } = renderField([first]);

    fireEvent.click(oneMCheckboxes()[0]);
    const rows = latestRows(onRowsChange);
    expect(rows[0].autoCompactWindow).toBe(250000);
    expect(rows[0].oneM).toBe(true);
  });
});
