import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  CLAUDE_SUBAGENT_EFFORT_OPTIONS,
  ClaudeStackSubagentFields,
  claudeStackSubagentSettings,
  claudeStackSubagentValue,
  sameClaudeStackSubagent,
} from "@/components/providers/mode/ClaudeStackSubagentFields";
import type { Settings } from "@/types";

const MODELS = [
  {
    id: "ccs-a/m-1",
    providerId: "a",
    displayName: "A / m-1",
    efforts: ["low"],
  },
];

beforeEach(() => {
  // jsdom 没有 scrollIntoView，Radix Select 打开时会调
  Element.prototype.scrollIntoView = vi.fn();
});

describe("ClaudeStackSubagentFields 思考强度", () => {
  const effortSelect = () =>
    screen.getByRole("combobox", { name: "子代理思考强度" });

  it("下拉列出跟随默认与全部档位", async () => {
    const user = userEvent.setup();
    render(
      <ClaudeStackSubagentFields
        models={MODELS}
        value={{ force: false, disableFork: false }}
        onChange={vi.fn()}
      />,
    );

    await user.click(effortSelect());
    expect(
      await screen.findByRole("option", { name: "跟随默认" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("option", { name: "关闭思考" }),
    ).toBeInTheDocument();
    for (const effort of CLAUDE_SUBAGENT_EFFORT_OPTIONS.filter(
      (item) => item !== "off",
    )) {
      expect(screen.getByRole("option", { name: effort })).toBeInTheDocument();
    }
  });

  it("选择档位产出 reasoningEffort 补丁", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(
      <ClaudeStackSubagentFields
        models={MODELS}
        value={{ force: false, disableFork: false }}
        onChange={onChange}
      />,
    );

    await user.click(effortSelect());
    await user.click(await screen.findByRole("option", { name: "high" }));

    expect(onChange).toHaveBeenCalledWith({
      force: false,
      disableFork: false,
      reasoningEffort: "high",
    });
  });

  it("选跟随默认清掉 reasoningEffort", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(
      <ClaudeStackSubagentFields
        models={MODELS}
        value={{ force: false, disableFork: false, reasoningEffort: "low" }}
        onChange={onChange}
      />,
    );

    await user.click(effortSelect());
    await user.click(await screen.findByRole("option", { name: "跟随默认" }));

    expect(onChange).toHaveBeenCalledWith({
      force: false,
      disableFork: false,
      reasoningEffort: undefined,
    });
  });

  it("手写的未知档位原样列出，不被下拉吞掉", async () => {
    const user = userEvent.setup();
    render(
      <ClaudeStackSubagentFields
        models={MODELS}
        value={{ force: false, disableFork: false, reasoningEffort: "custom" }}
        onChange={vi.fn()}
      />,
    );

    await user.click(effortSelect());
    expect(
      await screen.findByRole("option", { name: "custom" }),
    ).toBeInTheDocument();
  });

  it("子代理设置读写 settings 的 claudeStackSubagentReasoningEffort", () => {
    expect(
      claudeStackSubagentSettings({
        force: true,
        disableFork: false,
        reasoningEffort: "max",
      }),
    ).toMatchObject({
      claudeStackSubagentReasoningEffort: "max",
    });
    expect(
      claudeStackSubagentSettings({ force: false, disableFork: false }),
    ).toMatchObject({ claudeStackSubagentReasoningEffort: undefined });

    const settings = {
      claudeStackSubagentReasoningEffort: "xhigh",
    } as Settings;
    expect(claudeStackSubagentValue(settings).reasoningEffort).toBe("xhigh");
    // 空串按未设置处理
    expect(
      claudeStackSubagentValue({
        claudeStackSubagentReasoningEffort: "",
      } as Settings).reasoningEffort,
    ).toBeUndefined();
  });

  it("sameClaudeStackSubagent 比较思考强度", () => {
    const base = { force: false, disableFork: false };
    expect(
      sameClaudeStackSubagent(
        { ...base, reasoningEffort: "low" },
        { ...base, reasoningEffort: "low" },
      ),
    ).toBe(true);
    expect(
      sameClaudeStackSubagent(
        { ...base, reasoningEffort: "low" },
        { ...base, reasoningEffort: "high" },
      ),
    ).toBe(false);
    expect(
      sameClaudeStackSubagent(base, { ...base, reasoningEffort: "low" }),
    ).toBe(false);
  });

  it("开关与模型选择仍会保留 reasoningEffort", () => {
    const onChange = vi.fn();
    render(
      <ClaudeStackSubagentFields
        models={MODELS}
        value={{ force: false, disableFork: false, reasoningEffort: "medium" }}
        onChange={onChange}
      />,
    );

    fireEvent.click(
      screen.getByRole("switch", {
        name: "强制指定子代理模型",
      }),
    );
    expect(onChange).toHaveBeenCalledWith({
      force: true,
      disableFork: false,
      reasoningEffort: "medium",
    });
  });
});
