import { describe, expect, it, vi } from "vitest";
import {
  extractErrorMessage,
  translateMcpBackendError,
} from "@/utils/errorUtils";

describe("error utilities", () => {
  it("extracts Tauri string errors", () => {
    expect(extractErrorMessage("backend failed")).toBe("backend failed");
  });

  it("maps backend MCP errors to localized messages", () => {
    const t = vi.fn(
      (key: string, opts?: Record<string, unknown>) =>
        `${key}${opts ? JSON.stringify(opts) : ""}`,
    );

    expect(translateMcpBackendError("MCP 服务器 ID 不能为空", t)).toBe(
      "mcp.error.idRequired",
    );
    expect(
      translateMcpBackendError("stdio 类型的 MCP 服务器缺少 command 字段", t),
    ).toBe("mcp.error.commandRequired");
    expect(
      translateMcpBackendError("http 类型的 MCP 服务器缺少 url 字段", t),
    ).toBe("mcp.wizard.urlRequired");
    expect(translateMcpBackendError("解析 config.toml 失败", t)).toBe(
      "mcp.error.tomlInvalid",
    );
    expect(translateMcpBackendError("unrecognized error", t)).toBe("");
  });
});
