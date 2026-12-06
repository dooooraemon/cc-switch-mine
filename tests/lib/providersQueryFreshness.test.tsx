import type { PropsWithChildren } from "react";
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import {
  focusManager,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useManagedAccountUsers } from "@/components/providers/forms/hooks/useManagedAccountUsers";
import { providersApi } from "@/lib/api/providers";
import { providersQueryOptions } from "@/lib/query/queries";
import { createTestQueryClient } from "../utils/testQueryClient";

// Pi、Kimi、Copilot CLI 等应用的供应商列表现读客户端自己的文件，CC Switch 收不到外部改动的
// 事件：供应商页只能靠切回窗口重读。授权中心另在自己的订阅上缓存 30 秒。
describe("providers query freshness", () => {
  beforeEach(() => {
    focusManager.setFocused(true);
    vi.spyOn(providersApi, "getAll").mockResolvedValue({});
    vi.spyOn(providersApi, "getCurrent").mockResolvedValue("");
  });
  afterEach(() => {
    cleanup();
    focusManager.setFocused(undefined);
    vi.restoreAllMocks();
  });

  const setup = () => {
    const client = createTestQueryClient();
    const wrapper = ({ children }: PropsWithChildren) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const copilotCalls = () =>
      vi
        .mocked(providersApi.getAll)
        .mock.calls.filter(([app]) => app === "copilot").length;
    return { client, wrapper, copilotCalls };
  };

  it("rereads a native-file app's list as soon as the window regains focus", async () => {
    const { client, wrapper, copilotCalls } = setup();
    renderHook(() => useQuery(providersQueryOptions("copilot")), { wrapper });
    await waitFor(() => expect(copilotCalls()).toBe(1));

    act(() => focusManager.setFocused(false));
    act(() => focusManager.setFocused(true));

    await waitFor(() => expect(copilotCalls()).toBe(2));
    client.clear();
  });

  it("lets the auth center reuse a list fetched moments ago", async () => {
    const { client, wrapper } = setup();
    renderHook(() => useQuery(providersQueryOptions("agy")), {
      wrapper,
    });
    await waitFor(() =>
      expect(providersApi.getAll).toHaveBeenCalledWith("agy"),
    );
    const before = vi.mocked(providersApi.getAll).mock.calls.length;

    renderHook(() => useManagedAccountUsers("agy_oauth", null), {
      wrapper,
    });
    await act(async () => {});

    expect(vi.mocked(providersApi.getAll).mock.calls.length).toBe(before);
    client.clear();
  });
});
