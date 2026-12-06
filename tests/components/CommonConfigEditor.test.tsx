import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { providersApi } from "@/lib/api/providers";

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="settings-json-editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

function renderEditor(value: string, onChange = vi.fn()) {
  render(<CommonConfigEditor value={value} onChange={onChange} />);
  return onChange;
}

const hideAttributionCheckbox = () =>
  screen.getByRole("checkbox", { name: "claudeConfig.hideAttribution" });

describe("CommonConfigEditor hide attribution toggle", () => {
  it("requires sessionUrl=false to treat attribution as hidden", () => {
    renderEditor(
      JSON.stringify({ attribution: { commit: "", pr: "" } }, null, 2),
    );

    expect(hideAttributionCheckbox()).not.toBeChecked();
  });

  it("disables commit, PR, and session URL attribution", () => {
    const onChange = renderEditor("{}");

    fireEvent.click(hideAttributionCheckbox());

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(JSON.parse(onChange.mock.calls[0][0])).toEqual({
      attribution: {
        commit: "",
        pr: "",
        sessionUrl: false,
      },
    });
  });
});

describe("CommonConfigEditor merge live shared button", () => {
  it("renders merge button and updates value when merged content differs", async () => {
    const spy = vi
      .spyOn(providersApi, "mergeLiveSharedConfig")
      .mockResolvedValue(
        JSON.stringify({
          env: {
            ANTHROPIC_BASE_URL: "https://a.example",
            API_TIMEOUT_MS: "300000",
          },
        }),
      );
    const onChange = renderEditor(
      JSON.stringify({ env: { ANTHROPIC_BASE_URL: "https://a.example" } }),
    );

    fireEvent.click(
      screen.getByRole("button", { name: "provider.mergeLiveShared" }),
    );

    await waitFor(() => {
      expect(spy).toHaveBeenCalledWith(
        "claude",
        JSON.stringify({ env: { ANTHROPIC_BASE_URL: "https://a.example" } }),
        undefined,
      );
      expect(onChange).toHaveBeenCalledTimes(1);
    });
    spy.mockRestore();
  });
});

describe("CommonConfigEditor auto mode server toggle", () => {
  const autoModeServerCheckbox = () =>
    screen.getByRole("checkbox", {
      name: "claudeConfig.disableAutoModeServer",
    });

  it("reads CLAUDE_CODE_AUTO_MODE_SERVER=0 as checked", () => {
    renderEditor(
      JSON.stringify({ env: { CLAUDE_CODE_AUTO_MODE_SERVER: "0" } }),
    );

    expect(autoModeServerCheckbox()).toBeChecked();
  });

  it("writes and removes the env key", () => {
    const onChange = renderEditor(
      JSON.stringify({ env: { ANTHROPIC_BASE_URL: "https://gw.example" } }),
    );

    fireEvent.click(autoModeServerCheckbox());

    expect(JSON.parse(onChange.mock.calls[0][0])).toEqual({
      env: {
        ANTHROPIC_BASE_URL: "https://gw.example",
        CLAUDE_CODE_AUTO_MODE_SERVER: "0",
      },
    });
  });

  it("drops an emptied env when unchecked", () => {
    const onChange = renderEditor(
      JSON.stringify({ env: { CLAUDE_CODE_AUTO_MODE_SERVER: "0" } }),
    );

    fireEvent.click(autoModeServerCheckbox());

    expect(JSON.parse(onChange.mock.calls[0][0])).toEqual({});
  });
});

describe("CommonConfigEditor skipWebFetchPreflight toggle", () => {
  const skipCheckbox = () =>
    screen.getByRole("checkbox", {
      name: "claudeConfig.skipWebFetchPreflight",
    });

  it("reads a top-level true as checked", () => {
    renderEditor(JSON.stringify({ skipWebFetchPreflight: true }));

    expect(skipCheckbox()).toBeChecked();
  });

  it("only a boolean true counts as checked", () => {
    renderEditor(JSON.stringify({ skipWebFetchPreflight: "true" }));

    expect(skipCheckbox()).not.toBeChecked();
  });

  it("writes the top-level key when checked", () => {
    const onChange = renderEditor(
      JSON.stringify({ env: { ANTHROPIC_BASE_URL: "https://gw.example" } }),
    );

    fireEvent.click(skipCheckbox());

    expect(JSON.parse(onChange.mock.calls[0][0])).toEqual({
      env: { ANTHROPIC_BASE_URL: "https://gw.example" },
      skipWebFetchPreflight: true,
    });
  });

  it("removes the top-level key when unchecked", () => {
    const onChange = renderEditor(
      JSON.stringify({ skipWebFetchPreflight: true }),
    );

    fireEvent.click(skipCheckbox());

    expect(JSON.parse(onChange.mock.calls[0][0])).toEqual({});
  });

  it("syncs the checkbox when the JSON changes from outside", () => {
    const { rerender } = render(
      <CommonConfigEditor
        value={JSON.stringify({ skipWebFetchPreflight: true })}
        onChange={vi.fn()}
      />,
    );
    expect(skipCheckbox()).toBeChecked();

    rerender(
      <CommonConfigEditor value={JSON.stringify({})} onChange={vi.fn()} />,
    );
    expect(skipCheckbox()).not.toBeChecked();
  });
});

describe("CommonConfigEditor quick toggle help", () => {
  it("gives every toggle a help button that does not toggle it", () => {
    const onChange = renderEditor("{}");

    for (const key of [
      "hideAttribution",
      "enableToolSearch",
      "disableAutoUpgrade",
      "disableArtifact",
      "disableAutoModeServer",
      "skipWebFetchPreflight",
    ]) {
      const help = screen.getByRole("button", { name: `claudeConfig.${key}` });
      expect(help).toHaveAccessibleDescription(`claudeConfig.${key}Help`);
      fireEvent.click(help);
      expect(
        screen.getByRole("checkbox", { name: `claudeConfig.${key}` }),
      ).not.toBeChecked();
    }
    expect(onChange).not.toHaveBeenCalled();
  });
});
