import { describe, expect, test } from "bun:test";
import { findMentionTrigger } from "../../ui/src/lib/composer/mention-query";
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
