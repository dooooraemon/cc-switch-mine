import { describe, expect, it, vi } from "vitest";
import type { TFunction } from "i18next";
import type { Provider } from "@/types";
import type { AppMode } from "@/types/proxy";
import {
  buildAdditiveSections,
  buildSwitchSections,
  queueMoveSortUpdates,
  type ProviderSection,
  type SwitchModeInput,
} from "@/components/providers/presentation";

const t = ((key: string, options?: Record<string, unknown>) =>
  options && "count" in options
    ? `${key}:${String(options.count)}`
    : key) as unknown as TFunction;

const provider = (id: string, overrides: Partial<Provider> = {}): Provider => ({
  id,
  name: id,
  settingsConfig: {},
  ...overrides,
});

const official = provider("official", { category: "official" });
const relay = provider("relay");
const backup = provider("backup");
/** Claude 下走 OpenAI 格式：需要路由 */
const converted = provider("converted", { meta: { apiFormat: "openai_chat" } });

function actions() {
  return {
    switchDirect: vi.fn(),
    needsRouteDialog: vi.fn(),
    exitAndUse: vi.fn(),
    routeTo: vi.fn(),
    queueAdd: vi.fn(),
    queueRemove: vi.fn(),
    queueMove: vi.fn(),
    stackAdd: vi.fn(),
    stackRemove: vi.fn(),
    stackSetDefault: vi.fn(),
  };
}

function build(
  overrides: Partial<SwitchModeInput> & { active: AppMode; view: AppMode },
) {
  const input: SwitchModeInput = {
    app: "claude",
    t,
    providers: [official, relay, backup, converted],
    directId: "relay",
    routeId: null,
    failoverOn: false,
    queue: [],
    stackMembers: new Map(),
    routingReason: () => "reason",
    serviceRunning: true,
    actions: actions(),
    ...overrides,
  };
  return { sections: buildSwitchSections(input), input };
}

const item = (sections: ProviderSection[], id: string) => {
  for (const section of sections) {
    const found = section.items.find((entry) => entry.provider.id === id);
    if (found) return { section: section.key, ...found.presentation };
  }
  throw new Error(`no card for ${id}`);
};

const button = (sections: ProviderSection[], id: string, key: string) => {
  const found = item(sections, id).buttons.find((b) => b.key === key);
  if (!found) throw new Error(`no ${key} button on ${id}`);
  return found;
};

/** 「更多」菜单里的「设为默认」 */
const setDefaultItem = (sections: ProviderSection[], id: string) => {
  const found = item(sections, id).menuItems?.find(
    (m) => m.key === "setDefault",
  );
  if (!found) throw new Error(`no setDefault menu item on ${id}`);
  return found;
};

describe("buildSwitchSections — direct", () => {
  it("marks the direct provider in use and asks before switching to one that needs routing", () => {
    const { sections, input } = build({ active: "direct", view: "direct" });

    expect(item(sections, "relay")).toMatchObject({
      tone: "direct",
      status: { label: "providerCard.status.inUse", dot: "direct" },
      buttons: [],
    });
    button(sections, "backup", "switch").onClick();
    expect(input.actions.switchDirect).toHaveBeenCalledWith(backup);

    button(sections, "converted", "switch").onClick();
    expect(input.actions.needsRouteDialog).toHaveBeenCalledWith(converted);
    expect(item(sections, "converted").chips.map((c) => c.key)).toContain(
      "needsRoute",
    );
  });

  it("offers back-to-direct while viewing direct from routing, except for providers that need routing", () => {
    const { sections, input } = build({
      active: "route",
      view: "direct",
      routeId: "backup",
    });

    expect(item(sections, "relay").chips.map((c) => c.key)).toContain("direct");
    button(sections, "backup", "exitAndUse").onClick();
    expect(input.actions.exitAndUse).toHaveBeenCalledWith(backup);
    expect(
      button(sections, "converted", "exitAndUse").disabledReason,
    ).toBeTruthy();
  });
});

describe("buildSwitchSections — delete guard", () => {
  // 后端 is_referenced：直连指针、路由 / 聚合模式下的当前路由都删不掉，哪个视图都要标出来
  it("disables delete on the direct provider in every view", () => {
    for (const view of ["direct", "route", "stack"] as AppMode[]) {
      const { sections } = build({ active: "direct", view });
      expect(item(sections, "relay").deleteDisabledReason).toBe(
        "providerCard.reason.inUseCannotDelete",
      );
      expect(item(sections, "backup").deleteDisabledReason).toBeUndefined();
    }
  });

  it("also disables delete on the provider being routed to while routing", () => {
    const { sections } = build({
      active: "route",
      view: "direct",
      routeId: "backup",
    });
    // 直连那家此时不算在用，原因要说清是「退出路由后会回到它」（#8277）
    expect(item(sections, "relay").deleteDisabledReason).toBe(
      "providerCard.reason.directDefaultCannotDelete",
    );
    expect(item(sections, "backup").deleteDisabledReason).toBe(
      "providerCard.reason.inUseCannotDelete",
    );
    expect(item(sections, "converted").deleteDisabledReason).toBeUndefined();

    // 直连时 routeId 只是上次的路由，不算在用
    const direct = build({
      active: "direct",
      view: "route",
      routeId: "backup",
    });
    expect(
      item(direct.sections, "backup").deleteDisabledReason,
    ).toBeUndefined();
  });
});

describe("buildSwitchSections — route", () => {
  it("routes to a provider and keeps official subscriptions out", () => {
    const { sections, input } = build({
      active: "route",
      view: "route",
      routeId: "backup",
    });

    expect(item(sections, "backup")).toMatchObject({
      tone: "route",
      status: { label: "providerCard.status.routing" },
    });
    button(sections, "relay", "routeHere").onClick();
    expect(input.actions.routeTo).toHaveBeenCalledWith(relay);
    // 路由页上没有跟直连那家有关的操作，不标「直连时使用」
    expect(item(sections, "relay").chips).toEqual([]);
    expect(item(sections, "official").dim).toBe(true);
    expect(button(sections, "official", "blocked").disabledReason).toBe(
      "providerCard.reason.noRoute",
    );
  });

  it("splits the failover queue from the rest and only moves within the queue", () => {
    const { sections, input } = build({
      active: "route",
      view: "route",
      routeId: "relay",
      failoverOn: true,
      queue: ["relay", "backup"],
    });

    expect(sections.map((s) => [s.key, s.items.length])).toEqual([
      ["queue", 2],
      ["rest", 2],
    ]);
    expect(item(sections, "relay")).toMatchObject({
      tone: "route",
      showHealth: true,
      chips: [{ key: "priority", label: "P1" }],
    });
    expect(item(sections, "relay").move?.onUp).toBeUndefined();
    item(sections, "relay").move?.onDown?.();
    expect(input.actions.queueMove).toHaveBeenCalledWith(relay, 1);
    expect(item(sections, "backup").move?.onDown).toBeUndefined();

    button(sections, "converted", "queueAdd").onClick();
    expect(input.actions.queueAdd).toHaveBeenCalledWith(converted);
    button(sections, "backup", "queueRemove").onClick();
    expect(input.actions.queueRemove).toHaveBeenCalledWith(backup);

    // 直连那家不在队列里时也不标「直连时使用」
    const outside = build({
      active: "route",
      view: "route",
      routeId: "backup",
      failoverOn: true,
      queue: ["backup"],
    });
    expect(item(outside.sections, "relay")).toMatchObject({
      section: "rest",
      chips: [],
    });
  });

  it("numbers the queue by its full order and marks the recorded route, not the first visible card", () => {
    // 搜索把 P1 过滤掉了：剩下的卡序号、上下移仍按完整队列算
    const { sections, input } = build({
      active: "route",
      view: "route",
      routeId: "backup",
      failoverOn: true,
      queue: ["relay", "backup", "converted"],
      providers: [backup, converted],
    });

    expect(item(sections, "backup").chips).toEqual([
      { key: "priority", label: "P2", tone: "outline" },
    ]);
    expect(item(sections, "converted").chips[0].label).toBe("P3");
    item(sections, "backup").move?.onUp?.();
    expect(input.actions.queueMove).toHaveBeenCalledWith(backup, -1);
    expect(item(sections, "converted").move?.onDown).toBeUndefined();

    // 转移成功后后端记下的路由是 backup：「路由中」在它身上，不在队首
    expect(item(sections, "backup")).toMatchObject({
      tone: "route",
      status: { label: "providerCard.status.routing" },
    });
    expect(item(sections, "converted").status).toBeUndefined();

    // 记下的路由已不在队列里：退回队首
    const fallback = build({
      active: "route",
      view: "route",
      routeId: "official",
      failoverOn: true,
      queue: ["relay", "backup"],
    });
    expect(item(fallback.sections, "relay").tone).toBe("route");
    expect(item(fallback.sections, "backup").tone).toBeUndefined();
  });

  it("keeps Codex official accounts out of the failover queue with a reason", () => {
    // 后端 require_failover_provider 会拒绝；卡上要先说清楚，而不是点了没反应
    const managed = provider("managed", {
      settingsConfig: { auth: {}, config: "" },
      meta: {
        authBinding: {
          source: "managed_account",
          authProvider: "codex_oauth",
          accountId: "acct",
        },
      },
    } as Partial<Provider>);
    const { sections, input } = build({
      app: "codex",
      active: "route",
      view: "route",
      routeId: "relay",
      failoverOn: true,
      queue: ["relay"],
      providers: [relay, backup, managed],
    });

    expect(item(sections, "managed").dim).toBe(true);
    expect(button(sections, "managed", "blocked").disabledReason).toBe(
      "providerCard.reason.noFailover",
    );
    button(sections, "backup", "queueAdd").onClick();
    expect(input.actions.queueAdd).toHaveBeenCalledWith(backup);
  });

  it("keeps Antigravity's queue to the route's protocol", () => {
    // 后端 same_wire_protocol：agy 一个网关一种协议，代理不转格式
    const key = { GEMINI_API_KEY: "k" };
    const packy = provider("packy", { settingsConfig: { env: key } });
    const rc = provider("rc", { settingsConfig: { env: key } });
    const deepseek = provider("deepseek", {
      settingsConfig: { env: key, gateway: { wireProtocol: "openai" } },
    });
    const kimi = provider("kimi", {
      settingsConfig: { env: key, gateway: { wireProtocol: "openai" } },
    });
    const { sections } = build({
      app: "agy",
      active: "route",
      view: "route",
      routeId: "packy",
      failoverOn: true,
      // kimi 是路由换协议之前加进来的
      queue: ["packy", "kimi"],
      // 搜索把路由那家过滤掉了，也照样按它的协议判断
      providers: [rc, deepseek, kimi],
      routeProvider: packy,
    });

    expect(button(sections, "deepseek", "blocked").disabledReason).toBe(
      "providerCard.reason.noFailoverProtocol",
    );
    expect(button(sections, "rc", "queueAdd")).toBeDefined();
    expect(item(sections, "kimi").chips.map((chip) => chip.key)).toEqual([
      "priority",
      "otherProtocol",
    ]);
    expect(button(sections, "kimi", "queueRemove")).toBeDefined();
  });

  it("offers no row action while previewing route from direct", () => {
    const { sections } = build({
      active: "direct",
      view: "route",
      routeId: "backup",
    });

    // 进入路由只有通知条一个入口（目标在确认框里选、预选上次那家），行上没有主操作，
    // 也不标上次路由的那家和直连那家
    for (const id of ["relay", "backup", "converted"]) {
      expect(item(sections, id).buttons).toEqual([]);
      expect(item(sections, id).chips).toEqual([]);
      expect(item(sections, id).menuItems).toBeUndefined();
    }
    // 不能路由的官方订阅没有按钮可挂原因，原因在「官方」徽标上
    expect(item(sections, "official")).toMatchObject({
      dim: true,
      buttons: [],
      chips: [{ key: "official", title: "providerCard.reason.noRoute" }],
    });
  });
});

describe("buildSwitchSections — stack", () => {
  it("shows the default, members and available providers", () => {
    const { sections, input } = build({
      active: "stack",
      view: "stack",
      routeId: "relay",
      stackMembers: new Map([
        ["relay", 2],
        ["backup", 0],
      ]),
    });

    expect(sections.map((s) => [s.key, s.items.length])).toEqual([
      ["default", 1],
      ["members", 1],
      ["available", 2],
    ]);
    expect(item(sections, "relay")).toMatchObject({
      section: "default",
      tone: "stack",
      status: { label: "providerCard.status.currentDefault" },
    });
    // 发布了 0 个模型的成员要提醒
    expect(item(sections, "backup").chips[0]).toMatchObject({
      key: "models",
      tone: "warning",
    });
    // 行上只有名单的移除 / 添加；「设为默认」在「更多」菜单里
    expect(item(sections, "backup").buttons.map((b) => b.key)).toEqual([
      "remove",
    ]);
    button(sections, "backup", "remove").onClick();
    expect(input.actions.stackRemove).toHaveBeenCalledWith(backup);
    expect(setDefaultItem(sections, "backup")).toMatchObject({
      label: "providerCard.action.setDefault",
      disabledReason: undefined,
    });
    setDefaultItem(sections, "backup").onSelect();
    expect(input.actions.stackSetDefault).toHaveBeenCalledWith(backup);

    button(sections, "converted", "add").onClick();
    expect(input.actions.stackAdd).toHaveBeenCalledWith(converted);
    // 还没添加的也能直接设为默认
    setDefaultItem(sections, "converted").onSelect();
    expect(input.actions.stackSetDefault).toHaveBeenCalledWith(converted);
    // 默认那家自己没有这一项
    expect(item(sections, "relay").menuItems).toBeUndefined();
    // Claude 官方订阅不能进聚合，也做不了默认
    expect(button(sections, "official", "blocked").disabledReason).toBe(
      "providerCard.reason.noStack",
    );
    expect(item(sections, "official").menuItems).toBeUndefined();
  });

  it("previews the stack outside Stack mode: rows only edit the list", () => {
    const { sections, input } = build({
      active: "direct",
      view: "stack",
      routeId: null,
      stackMembers: new Map([["backup", 1]]),
    });

    // 没有路由目标时，默认那家落在直连那家
    expect(item(sections, "relay")).toMatchObject({
      section: "default",
      tone: undefined,
      status: { label: "providerCard.status.defaultAfterSwitch" },
    });
    // 行上没有会切模式的按钮，只有名单的添加 / 移除
    expect(item(sections, "backup").buttons.map((b) => b.key)).toEqual([
      "remove",
    ]);
    expect(item(sections, "converted").buttons.map((b) => b.key)).toEqual([
      "add",
    ]);
    button(sections, "converted", "add").onClick();
    expect(input.actions.stackAdd).toHaveBeenCalledWith(converted);
    button(sections, "backup", "remove").onClick();
    expect(input.actions.stackRemove).toHaveBeenCalledWith(backup);
    expect(input.actions.stackSetDefault).not.toHaveBeenCalled();
    // 「设为默认」在「更多」菜单里：直连时能点（只记下选择）
    expect(setDefaultItem(sections, "backup").disabledReason).toBeUndefined();
    setDefaultItem(sections, "converted").onSelect();
    expect(input.actions.stackSetDefault).toHaveBeenCalledWith(converted);
  });

  it("does not let the Stack default change from the preview while routing", () => {
    // 默认和路由目标是同一个指针：路由中改它就是当场换路由
    const { sections } = build({
      active: "route",
      view: "stack",
      routeId: "relay",
      stackMembers: new Map([["backup", 1]]),
    });

    expect(item(sections, "relay").section).toBe("default");
    for (const id of ["backup", "converted"]) {
      expect(setDefaultItem(sections, id).disabledReason).toBe(
        "providerCard.reason.defaultWhileRouting",
      );
    }
  });

  it("shows a Codex official account outside Stack mode with only the reason it cannot be added", () => {
    const account = provider("account", {
      category: "official",
      settingsConfig: { auth: {}, config: "" },
    });
    const { sections } = build({
      app: "codex",
      active: "direct",
      view: "stack",
      providers: [relay, account],
    });

    expect(item(sections, "account").section).toBe("available");
    expect(item(sections, "account").buttons.map((b) => b.key)).toEqual([
      "add",
    ]);
    expect(button(sections, "account", "add").disabledReason).toBe(
      "providerCard.reason.officialStack",
    );
    // 它能做默认
    expect(setDefaultItem(sections, "account").disabledReason).toBeUndefined();
  });

  it("never lets ChatGPT accounts be added in Codex Stack mode, even legacy cards without a category", () => {
    const managed = provider("managed", {
      settingsConfig: { auth: {}, config: "" },
      meta: {
        authBinding: {
          source: "managed_account",
          authProvider: "codex_oauth",
          accountId: "acct",
        },
      },
    } as Partial<Provider>);
    const { sections, input } = build({
      app: "codex",
      active: "stack",
      view: "stack",
      providers: [relay, backup, managed],
      routeId: "relay",
      stackMembers: new Map([["relay", 1]]),
    });

    expect(item(sections, "managed").chips.map((c) => c.key)).toContain(
      "official",
    );
    expect(button(sections, "managed", "add").disabledReason).toBe(
      "providerCard.reason.officialStack",
    );
    setDefaultItem(sections, "managed").onSelect();
    expect(input.actions.stackSetDefault).toHaveBeenCalledWith(managed);
  });
});

describe("buildSwitchSections — Antigravity stack", () => {
  it("only takes members that speak the default's protocol", () => {
    // 后端 stack::agy_unpublished_reason / check_stack_member：一个网关一种协议
    const key = { GEMINI_API_KEY: "k" };
    const packy = provider("packy", { settingsConfig: { env: key } });
    const rc = provider("rc", { settingsConfig: { env: key } });
    const deepseek = provider("deepseek", {
      settingsConfig: { env: key, gateway: { wireProtocol: "openai" } },
    });
    const kimi = provider("kimi", {
      settingsConfig: { env: key, gateway: { wireProtocol: "openai" } },
    });
    const keyless = provider("keyless", { settingsConfig: { env: {} } });
    const { sections } = build({
      app: "agy",
      active: "stack",
      view: "stack",
      routeId: "packy",
      // kimi 是默认那家换协议之前加进来的
      stackMembers: new Map([
        ["packy", 0],
        ["kimi", 0],
      ]),
      // 搜索把默认那家过滤掉了，也照样按它的协议判断
      providers: [rc, deepseek, kimi, keyless],
      routeProvider: packy,
    });

    expect(button(sections, "rc", "add")).toBeDefined();
    expect(button(sections, "deepseek", "blocked").disabledReason).toBe(
      "providerCard.reason.noStackProtocol",
    );
    expect(button(sections, "keyless", "blocked").disabledReason).toBe(
      "providerCard.reason.noRouteNoKey",
    );
    expect(item(sections, "kimi")).toMatchObject({ section: "members" });
    expect(item(sections, "kimi").chips[0]).toMatchObject({
      key: "otherProtocol",
      title: "providerCard.reason.stackProtocolUnpublished",
    });
    expect(button(sections, "kimi", "remove")).toBeDefined();
    expect(
      sections.find((section) => section.key === "default")?.help?.body,
    ).toBe("providerCard.section.stackDefaultHelpAgy");
  });
});

describe("buildAdditiveSections", () => {
  const additiveActions = () => ({
    add: vi.fn(),
    remove: vi.fn(),
    disableOmo: vi.fn(),
    setDefault: vi.fn(),
  });

  it("keeps Copilot official cards as launchers and makes BYOK cards additive", () => {
    const byokConfig = {
      provider: { type: "openai", baseUrl: "https://api.example.com/v1" },
      models: [{ id: "m" }],
    };
    const login = provider("login", {
      settingsConfig: { env: { COPILOT_MODEL: "gpt-5.4" } },
    });
    const current = provider("current", { settingsConfig: byokConfig });
    const other = provider("other", { settingsConfig: byokConfig });
    const saved = provider("saved", { settingsConfig: byokConfig });
    const actions = { ...additiveActions(), openTerminal: vi.fn() };
    const sections = buildAdditiveSections({
      app: "copilot",
      t,
      providers: [login, current, other, saved],
      isInConfig: (p) => p.id === "current" || p.id === "other",
      copilotDefaultId: "current",
      actions,
    });

    // 官方卡并进「已添加」排在最前，仍只有「打开终端」
    expect(sections.map((section) => section.key)).toEqual([
      "added",
      "available",
    ]);
    expect(sections[0].items.map((entry) => entry.provider.id)).toEqual([
      "login",
      "current",
      "other",
    ]);
    expect(item(sections, "login").buttons.map((b) => b.key)).toEqual([
      "openTerminal",
    ]);
    button(sections, "login", "openTerminal").onClick();
    expect(actions.openTerminal).toHaveBeenCalledWith(login);
    expect(actions.add).not.toHaveBeenCalled();

    button(sections, "saved", "add").onClick();
    expect(actions.add).toHaveBeenCalledWith(saved);
    button(sections, "other", "remove").onClick();
    expect(actions.remove).toHaveBeenCalledWith(other);
    // Copilot 里没有「设为默认」：换默认模型在 copilot 的 /model 里
    expect(item(sections, "other").menuItems).toBeUndefined();

    // 默认那家：标「默认」，不能移除也不能删
    expect(item(sections, "current").status?.label).toBe(
      "providerCard.status.default",
    );
    expect(button(sections, "current", "remove").disabledReason).toBe(
      "copilot.defaultCannotRemove",
    );
    expect(item(sections, "current").deleteDisabledReason).toBe(
      "copilot.defaultCannotRemove",
    );
  });

  it("keeps only the added and available groups when there is no Copilot official card", () => {
    const sections = buildAdditiveSections({
      app: "copilot",
      t,
      providers: [
        provider("relay", {
          settingsConfig: { provider: { baseUrl: "http://x/v1" }, models: [] },
        }),
      ],
      isInConfig: () => false,
      actions: additiveActions(),
    });
    expect(sections.map((section) => section.key)).toEqual([
      "added",
      "available",
    ]);
  });
});

describe("queueMoveSortUpdates", () => {
  it("swaps the two positions of a sorted queue", () => {
    expect(
      queueMoveSortUpdates(
        [
          { providerId: "a", sortIndex: 1 },
          { providerId: "b", sortIndex: 4 },
        ],
        {},
        "b",
        -1,
      ),
    ).toEqual([
      { id: "b", sortIndex: 1 },
      { id: "a", sortIndex: 4 },
    ]);
  });

  it("keeps positions distinct when sort indexes tie", () => {
    expect(
      queueMoveSortUpdates(
        [
          { providerId: "a", sortIndex: 2 },
          { providerId: "b", sortIndex: 2 },
        ],
        {},
        "b",
        -1,
      ),
    ).toEqual([
      { id: "b", sortIndex: 2 },
      { id: "a", sortIndex: 3 },
    ]);
  });

  it("keeps positions distinct when an unsorted provider falls back onto a used index", () => {
    // b 没有 sortIndex，用下标 1 兜底，正好撞上 a 的 1
    expect(
      queueMoveSortUpdates(
        [{ providerId: "a", sortIndex: 1 }, { providerId: "b" }],
        {},
        "b",
        -1,
      ),
    ).toEqual([
      { id: "b", sortIndex: 1 },
      { id: "a", sortIndex: 2 },
    ]);
  });

  it("returns null when the move would leave the queue", () => {
    const items = [
      { providerId: "a", sortIndex: 0 },
      { providerId: "b", sortIndex: 1 },
    ];
    expect(queueMoveSortUpdates(items, {}, "a", -1)).toBeNull();
    expect(queueMoveSortUpdates(items, {}, "b", 1)).toBeNull();
    expect(queueMoveSortUpdates(items, {}, "x", 1)).toBeNull();
  });
});

describe("Antigravity switch cards", () => {
  it("switch the gateway directly: in use, switch, and no routing chips", () => {
    const { sections, input } = build({
      app: "agy",
      active: "direct",
      view: "direct",
      providers: [official, relay],
      directId: "relay",
      serviceRunning: false,
    });
    expect(item(sections, "relay").status?.label).toBe(
      "providerCard.status.inUse",
    );
    expect(item(sections, "relay").deleteDisabledReason).toBe(
      "providerCard.reason.inUseCannotDelete",
    );
    expect(item(sections, "official").chips.map((chip) => chip.key)).toEqual([
      "official",
    ]);
    button(sections, "official", "switch").onClick();
    expect(input.actions.switchDirect).toHaveBeenCalledWith(official);
  });
});
