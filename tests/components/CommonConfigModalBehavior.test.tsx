import type { ReactNode } from "react";
import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import CodexConfigEditor from "@/components/providers/forms/CodexConfigEditor";
import { AgyConfigEditor } from "@/components/providers/forms/AgyConfigEditor";

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    title,
    onClose,
    children,
    footer,
  }: {
    isOpen: boolean;
    title: string;
    onClose: () => void;
    children: ReactNode;
    footer?: ReactNode;
  }) =>
    isOpen ? (
      <div data-testid="common-config-panel">
        <button type="button" onClick={onClose}>
          panel-close
        </button>
        <h2>{title}</h2>
        <div>{children}</div>
        <div>{footer}</div>
      </div>
    ) : null,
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
      value={value}
      onChange={(event) => onChange(event.target.value)}
      aria-label="mock-editor"
    />
  ),
}));

describe("Common config modals", () => {
  it("shows merge buttons on Codex auth and config sections without inactive fields panel", () => {
    render(
      <CodexConfigEditor
        authValue="{}"
        configValue=""
        onAuthChange={() => {}}
        onConfigChange={() => {}}
        authError=""
        configError=""
      />,
    );

    expect(
      screen.queryByRole("button", {
        name: /codexConfig.editCommonConfig|编辑通用配置/,
      }),
    ).not.toBeInTheDocument();
    expect(
      screen.getAllByRole("button", { name: "provider.mergeLiveShared" }),
    ).toHaveLength(2);
  });
});

it("describes Antigravity's config.json and renders merge button", () => {
  render(<AgyConfigEditor value="{}" onChange={vi.fn()} />);
  for (const key of ["keyFieldsHint", "configJson"]) {
    expect(screen.getByText(`provider.form.agy.${key}`)).toBeInTheDocument();
  }
  expect(
    screen.getByRole("button", { name: "provider.mergeLiveShared" }),
  ).toBeInTheDocument();
  expect(screen.queryByText(/Gemini CLI/)).not.toBeInTheDocument();
});
