import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { findMentionTrigger } from "../../ui/src/lib/composer/mention-query";
import { Dock, type DockPlace } from "../../ui/src/lib/dock/dock.svelte";
import { dockShortcut } from "../../ui/src/lib/dock/keys";
import { isItemTab } from "../../ui/src/lib/dock/surface-id";
import { tabMemory, WORKSPACE_DOCK_KEY } from "../../ui/src/lib/dock/tab-memory.svelte";
import { clampPanelWidth, panelMaxWidth } from "../../ui/src/lib/panel-width";
import { canSplitWorkspace, Workspace } from "../../ui/src/lib/workspace.svelte";

describe("Workspace side-by-side dock", () => {
  test("enforces 1000px workspace width threshold after sidebar", () => {
    expect(canSplitWorkspace(1480, 270)).toBe(true);
    expect(canSplitWorkspace(1180, 250)).toBe(false);
    expect(canSplitWorkspace(1180, 0)).toBe(true);
  });

  test("switches seamlessly between tabbed and side-by-side modes while preserving surfaces", () => {
    const ws = new Workspace();
    ws.select("terminal");
    expect(ws.surface).toBe("terminal");

    ws.setLayout("split", true);
    expect(ws.layout).toBe("split");
    expect(ws.surface).toBe("thread");
    expect(ws.dockOpen).toBe(true);
    expect(ws.dockTabs).toEqual(["terminal"]);
    expect(ws.activeDockTab).toBe("terminal");

    ws.openInDock("changes");
    expect(ws.dockTabs).toEqual(["terminal", "changes"]);
    expect(ws.activeDockTab).toBe("changes");
    expect(ws.mountedDockTabs).toContain("terminal");

    ws.setLayout("focus", true);
    expect(ws.layout).toBe("focus");
    expect(ws.surface).toBe("changes");
    expect(ws.dockMaximized).toBe(false);
  });

  test("toggles, reorders, maximizes, closes, and reconciles dock tabs", () => {
    const ws = new Workspace();
    ws.setLayout("split", true);
    ws.openInDock("terminal");
    ws.openInDock("history");
    ws.openInDock("subagent:child-1");
    expect(ws.dockTabs).toEqual(["changes", "terminal", "history", "subagent:child-1"]);

    ws.moveDockTab("history", "changes");
    expect(ws.dockTabs).toEqual(["history", "changes", "terminal", "subagent:child-1"]);

    // Clicking active header chip collapses dock while keeping open tabs intact.
    ws.toggleDockSurface("subagent:child-1");
    expect(ws.dockOpen).toBe(false);
    expect(ws.dockTabs).toHaveLength(4);

    // Clicking again reopens and activates.
    ws.toggleDockSurface("terminal");
    expect(ws.dockOpen).toBe(true);
    expect(ws.activeDockTab).toBe("terminal");

    ws.toggleDockMaximized();
    expect(ws.dockMaximized).toBe(true);

    // Reconciling removes stale subagent tab without touching standard tabs.
    ws.reconcile(new Set(), new Set());
    expect(ws.dockTabs).toEqual(["history", "changes", "terminal"]);

    // Closing tabs selects neighbor and collapses dock when last tab closes.
    ws.closeDockTab("terminal");
    expect(ws.activeDockTab).toBe("changes");
    ws.closeDockTab("changes");
    expect(ws.activeDockTab).toBe("history");
    ws.closeDockTab("history");
    expect(ws.dockTabs).toEqual([]);
    expect(ws.dockOpen).toBe(false);
    expect(ws.dockMaximized).toBe(false);
    expect(ws.activeDockTab).toBeNull();
  });

  test("restores validated layout and standard dock tabs", () => {
    const ws = new Workspace();
    ws.restore(
      "split",
      JSON.stringify({ open: true, tabs: ["terminal", "changes"], active: "terminal" }),
    );
    expect(ws.layout).toBe("split");
    expect(ws.dockOpen).toBe(true);
    expect(ws.dockTabs).toEqual(["terminal", "changes"]);
    expect(ws.activeDockTab).toBe("terminal");
  });
});

describe("tabs of the row", () => {
  const stored = new Map<string, string>();
  const lasting = new Map<string, string>();
  const original = [globalThis.localStorage, globalThis.sessionStorage] as const;
  const storage = (map: Map<string, string>) =>
    ({
      get length() {
        return map.size;
      },
      key: (at: number) => [...map.keys()][at] ?? null,
      getItem: (key: string) => map.get(key) ?? null,
      setItem: (key: string, value: string) => void map.set(key, value),
      removeItem: (key: string) => void map.delete(key),
    }) as Storage;
  beforeEach(() => {
    stored.clear();
    lasting.clear();
    globalThis.sessionStorage = storage(stored);
    globalThis.localStorage = storage(lasting);
  });
  afterEach(() => {
    tabMemory.setKeep(false);
    [globalThis.localStorage, globalThis.sessionStorage] = original;
  });

  test("tabs outlive the app only when asked to", () => {
    const reopened = () => {
      const ws = new Workspace();
      ws.enterProject("/one");
      return ws.dockTabs;
    };
    lasting.set(`${WORKSPACE_DOCK_KEY}:/old`, "from an earlier version");
    const ws = new Workspace();
    ws.enterProject("/one");
    ws.openInDock("file:a.ts");
    expect(reopened()).toEqual(["file:a.ts"]);
    tabMemory.setKeep(true);
    stored.clear();
    expect(reopened()).toEqual(["file:a.ts"]);
    expect(lasting.has(`${WORKSPACE_DOCK_KEY}:/old`)).toBe(false);
    tabMemory.setKeep(false);
    expect(reopened()).toEqual(["file:a.ts"]);
    stored.clear();
    expect(reopened()).toEqual([]);
  });

  test("a preview gives its place to the next one until it is kept", () => {
    const ws = new Workspace();
    ws.openInDock("changes");
    ws.openInDock("file:a.ts", true);
    ws.openInDock("file:b.ts", true);
    expect(ws.dockTabs).toEqual(["changes", "file:b.ts"]);
    ws.keepDockTab("file:b.ts");
    ws.openInDock("file:c.ts", true);
    expect(ws.dockTabs).toEqual(["changes", "file:b.ts", "file:c.ts"]);
    expect(ws.previewTab).toBe("file:c.ts");
  });

  test("closed tabs come back, last one first, and a renamed one keeps its place", () => {
    const ws = new Workspace();
    ws.openInDock("file:a.ts");
    ws.openInDock("file:b.ts");
    ws.openInDock("changes");
    ws.closeDockTab("file:a.ts");
    ws.closeDockTab("file:b.ts");
    expect(ws.canReopen).toBe(true);
    expect(ws.reopenDockTab(true)).toBe(true);
    expect(ws.activeDockTab).toBe("file:b.ts");
    ws.renameDockTab("changes", "git");
    expect(ws.dockTabs).toEqual(["git", "file:b.ts"]);
    expect(ws.reopenDockTab(true)).toBe(true);
    expect(ws.reopenDockTab(true)).toBe(false);
  });

  test("Git closed over the full width comes back before a tab closed earlier", () => {
    const ws = new Workspace();
    const dock = new Dock({} as never, ws, {} as never, { split: () => false } as DockPlace);
    dock.open("chat:c1");
    dock.closeActive();
    for (const id of ["git", "pull"] as const) {
      dock.open(id);
      dock.closeActive();
      expect(ws.surface).toBe("thread");
      dock.reopen();
      expect(ws.surface).toBe(id);
      dock.closeActive();
    }
    dock.reopen();
    dock.reopen();
    dock.reopen();
    expect([ws.surface, ws.canReopen]).toEqual(["chat:c1", false]);
  });

  test("over the full width terminals share one page, beside the conversation each has a tab", () => {
    const ws = new Workspace();
    const selected: string[] = [];
    const run = { terminals: { select: (id: string) => selected.push(id) } };
    const place = { split: () => ws.layout === "split" } as DockPlace;
    const dock = new Dock(run as never, ws, {} as never, place);
    dock.open("terminal:t1");
    expect([ws.surface, ws.dockTabs, selected]).toEqual(["terminal", [], ["t1"]]);
    ws.setLayout("split");
    ws.openInDock("terminal:t2");
    ws.setLayout("focus");
    expect(ws.surface).toBe("terminal");
    ws.setLayout("split");
    expect(ws.activeDockTab).toBe("terminal:t2");
    expect(ws.dockTabs).toEqual(["terminal", "terminal:t2"]);
  });

  test("the row over the full width shows the browser once the chat has one, or while it is open", () => {
    const ws = new Workspace();
    let present = false;
    const panels = [
      { id: "changes", label: "Changes", icon: "edit" },
      { id: "browser", label: "Browser", icon: "browser" },
    ] as const;
    const place = { panels: () => panels, hasBrowser: () => present } as unknown as DockPlace;
    const dock = new Dock({} as never, ws, {} as never, place);
    const row = () => dock.headerTabs().map((tab) => tab.id);
    expect(row()).toEqual(["thread", "changes"]);
    ws.select("browser");
    expect(row()).toEqual(["thread", "changes", "browser"]);
    ws.select("thread");
    present = true;
    expect(row()).toEqual(["thread", "changes", "browser"]);
  });

  test("each project keeps its own tabs, without its shells", () => {
    const ws = new Workspace();
    ws.enterProject("/one");
    ws.openInDock("file:a.ts");
    ws.openInDock("terminal:t1");
    ws.enterProject("/two");
    ws.openInDock("file:b.ts");
    ws.enterProject("/one");
    expect(ws.dockTabs).toEqual(["file:a.ts"]);
    ws.enterProject("/two");
    expect(ws.dockTabs).toContain("file:b.ts");
  });

  test("broken storage restores nothing and keeps what can be read", () => {
    for (const value of ["{", "null", '{"tabs":1}']) {
      stored.set(`${WORKSPACE_DOCK_KEY}:/broken`, value);
      const ws = new Workspace();
      ws.enterProject("/broken");
      expect(ws.dockTabs).toEqual([]);
    }
    const ws = new Workspace();
    ws.restore(
      "split",
      JSON.stringify({ open: true, tabs: [7, "nonsense", "terminal:t1", "chat:s1"], active: "x" }),
    );
    expect(ws.dockTabs).toEqual(["chat:s1"]);
    expect(ws.activeDockTab).toBe("chat:s1");
  });

  test("a chat tab closes only after the list held the chat and lost it", () => {
    const ws = new Workspace();
    ws.openInDock("chat:old");
    ws.openInDock("chat:unsent");
    const run = {
      connection: "ready",
      sessions: [] as { id: string }[],
      terminals: { tabs: [] },
    };
    const dock = new Dock(run as never, ws, {} as never, {} as DockPlace);
    const prune = () => ws.reconcile(new Set(), new Set(), dock.known());
    prune();
    expect(ws.dockTabs).toEqual(["chat:old", "chat:unsent"]);
    run.sessions = [{ id: "old" }];
    prune();
    run.sessions = [];
    prune();
    expect(ws.dockTabs).toEqual(["chat:unsent"]);
  });

  test("tab keys work on any layout and leave Ctrl to text editing on a Mac", () => {
    const key = (init: Partial<KeyboardEvent>) =>
      ({
        altKey: false,
        ctrlKey: false,
        metaKey: false,
        shiftKey: false,
        ...init,
      }) as KeyboardEvent;
    expect(dockShortcut(key({ ctrlKey: true, key: "е", code: "KeyT" }), false)).toBe("new");
    expect(
      dockShortcut(key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" }), false),
    ).toBe("reopen");
    expect(dockShortcut(key({ ctrlKey: true, key: "p", code: "KeyP" }), false)).toBe("new");
    expect(dockShortcut(key({ ctrlKey: true, key: "w", code: "KeyW" }), false)).toBe("close");
    expect(dockShortcut(key({ ctrlKey: true, shiftKey: true, key: "Tab" }), true)).toBe("previous");
    expect(dockShortcut(key({ ctrlKey: true, key: "w", code: "KeyW" }), true)).toBeNull();
    expect(
      dockShortcut(key({ ctrlKey: true, altKey: true, key: "t", code: "KeyT" }), false),
    ).toBeNull();
  });

  test("the panel takes up to 60 percent and leaves the conversation 380px", () => {
    expect(panelMaxWidth(2000)).toBe(1200);
    expect(panelMaxWidth(900)).toBe(520);
    expect(panelMaxWidth(600)).toBe(340);
    expect(clampPanelWidth(5000, 1200)).toBe(720);
    expect(clampPanelWidth(10, 1200)).toBe(340);
  });
});

describe("findMentionTrigger", () => {
  test("detects valid @ triggers and ignores mid-word or existing mentions", () => {
    expect(findMentionTrigger("check @src/app", 14, [])).toEqual({ start: 6, query: "src/app" });
    expect(findMentionTrigger("email@example.com", 17, [])).toBeNull();
    expect(findMentionTrigger("@hello world", 12, [])).toBeNull();
    expect(
      findMentionTrigger("@file", 5, [
        {
          kind: "file",
          label: "file",
          path: "file",
          start: 0,
          end: 5,
        },
      ]),
    ).toBeNull();
  });
});

test("the panel of agent chats is not a chat of its own", () => {
  expect(isItemTab("chats")).toBe(false);
  expect(isItemTab("chat:")).toBe(false);
  expect(isItemTab("chat:s1")).toBe(true);
});
