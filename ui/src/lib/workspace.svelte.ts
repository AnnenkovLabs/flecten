import { z } from "zod";
import { trackUiAction } from "./telemetry";
import type { TabId } from "./types";

export type SubagentTab = `subagent:${string}`;
export type ModuleTab = `module:${string}:${string}`;
export type DockSurfaceId = "chats" | TabId | SubagentTab | ModuleTab;
export type WorkspaceSurface = "thread" | DockSurfaceId;
export type WorkspaceLayout = "focus" | "split";

export const WORKSPACE_LAYOUT_KEY = "flecten.workspace-layout";
export const WORKSPACE_DOCK_KEY = "flecten.workspace-dock";
export const WORKSPACE_LAYOUT_EVENT = "flecten:workspace-layout";

const layoutSchema = z.enum(["focus", "split"]);
const standardTabSchema = z.enum(["changes", "history", "terminal"]);
const dockStorageSchema = z.object({
  open: z.boolean(),
  tabs: z.array(standardTabSchema).max(3),
  active: standardTabSchema.nullable(),
});

export function isStandardTab(surface: WorkspaceSurface): surface is TabId {
  return surface === "changes" || surface === "history" || surface === "terminal";
}

export function isDockSurface(surface: WorkspaceSurface): surface is DockSurfaceId {
  return surface !== "thread";
}

/** Keep a readable conversation beside a useful review pane, including when the sidebar is open. */
export function canSplitWorkspace(width: number, sidebarWidth: number): boolean {
  return width - sidebarWidth >= 1000;
}

export function readStoredWorkspaceLayout(): WorkspaceLayout {
  if (typeof localStorage === "undefined") return "focus";
  try {
    const raw =
      localStorage.getItem(WORKSPACE_LAYOUT_KEY) ?? localStorage.getItem("liquid.workspace-layout");
    const parsed = layoutSchema.safeParse(raw);
    return parsed.success ? parsed.data : "focus";
  } catch {
    return "focus";
  }
}

export function writeStoredWorkspaceLayout(layout: WorkspaceLayout): void {
  if (typeof localStorage !== "undefined") {
    try {
      localStorage.setItem(WORKSPACE_LAYOUT_KEY, layout);
    } catch {
      /* Optional preference storage. */
    }
  }
  if (typeof window !== "undefined") {
    window.dispatchEvent(
      new CustomEvent<WorkspaceLayout>(WORKSPACE_LAYOUT_EVENT, { detail: layout }),
    );
  }
}

export class Workspace {
  listenLayout(canSplit: () => boolean) {
    const onLayoutEvent = (event: Event) => {
      const next = (event as CustomEvent<WorkspaceLayout>).detail;
      if (next === "focus" || next === "split") this.setLayout(next, canSplit());
    };
    window.addEventListener(WORKSPACE_LAYOUT_EVENT, onLayoutEvent);
    return () => window.removeEventListener(WORKSPACE_LAYOUT_EVENT, onLayoutEvent);
  }

  surface = $state<WorkspaceSurface>("thread");
  panel = $state<TabId>("changes");
  layout = $state<WorkspaceLayout>("focus");
  dockOpen = $state(false);
  dockTabs = $state<DockSurfaceId[]>([]);
  activeDockTab = $state<DockSurfaceId | null>(null);
  dockMaximized = $state(false);
  mountedDockTabs = $state<DockSurfaceId[]>([]);

  restore(layoutValue: unknown, dockValue?: unknown): void {
    const parsed = layoutSchema.safeParse(layoutValue);
    if (parsed.success) this.layout = parsed.data;
    if (typeof dockValue === "string") {
      try {
        const parsedDock = dockStorageSchema.safeParse(JSON.parse(dockValue));
        if (parsedDock.success) {
          const uniqueTabs = [...new Set(parsedDock.data.tabs)];
          this.dockTabs = uniqueTabs;
          this.activeDockTab =
            parsedDock.data.active && uniqueTabs.includes(parsedDock.data.active)
              ? parsedDock.data.active
              : (uniqueTabs[0] ?? null);
          this.dockOpen = parsedDock.data.open && uniqueTabs.length > 0;
          if (this.activeDockTab) {
            this.panel = this.activeDockTab as TabId;
            this.mountedDockTabs = [this.activeDockTab];
          }
        }
      } catch {
        /* Ignore malformed stored dock state. */
      }
    }
  }

  persistDock(): void {
    if (typeof localStorage === "undefined") return;
    try {
      const tabs = this.dockTabs.filter(isStandardTab);
      const active =
        this.activeDockTab && isStandardTab(this.activeDockTab) && tabs.includes(this.activeDockTab)
          ? this.activeDockTab
          : (tabs[0] ?? null);
      localStorage.setItem(
        WORKSPACE_DOCK_KEY,
        JSON.stringify({ open: this.dockOpen && tabs.length > 0, tabs, active }),
      );
    } catch {
      /* Optional preference storage. */
    }
  }

  select(surface: WorkspaceSurface, splitActive = false): void {
    if (splitActive) {
      if (surface === "thread") {
        this.surface = "thread";
        this.dockMaximized = false;
        return;
      }
      this.openInDock(surface);
      return;
    }
    this.surface = surface;
    if (isStandardTab(surface)) this.panel = surface;
  }

  openInDock(surface: DockSurfaceId): void {
    if (!this.dockTabs.includes(surface)) {
      this.dockTabs = [...this.dockTabs, surface];
    }
    if (!this.mountedDockTabs.includes(surface)) {
      this.mountedDockTabs = [...this.mountedDockTabs, surface];
    }
    this.activeDockTab = surface;
    this.dockOpen = true;
    if (isStandardTab(surface)) this.panel = surface;
    this.persistDock();
  }

  /** Clicking an active header chip collapses the dock while preserving its open tabs. */
  toggleDockSurface(surface: DockSurfaceId): void {
    if (this.dockOpen && this.activeDockTab === surface) {
      this.dockOpen = false;
      this.dockMaximized = false;
      this.persistDock();
      return;
    }
    this.openInDock(surface);
  }

  activateDockTab(surface: DockSurfaceId): void {
    if (!this.dockTabs.includes(surface)) {
      this.openInDock(surface);
      return;
    }
    if (!this.mountedDockTabs.includes(surface)) {
      this.mountedDockTabs = [...this.mountedDockTabs, surface];
    }
    this.activeDockTab = surface;
    this.dockOpen = true;
    if (isStandardTab(surface)) this.panel = surface;
    this.persistDock();
  }

  closeDockTab(surface: DockSurfaceId): void {
    const index = this.dockTabs.indexOf(surface);
    if (index < 0) return;
    const nextTabs = this.dockTabs.filter((id) => id !== surface);
    this.dockTabs = nextTabs;
    this.mountedDockTabs = this.mountedDockTabs.filter((id) => id !== surface);
    if (this.activeDockTab === surface) {
      this.activeDockTab = nextTabs[index] ?? nextTabs[index - 1] ?? null;
    }
    if (nextTabs.length === 0) {
      this.dockOpen = false;
      this.dockMaximized = false;
    }
    this.persistDock();
  }

  moveDockTab(fromId: DockSurfaceId, toId: DockSurfaceId): void {
    const fromIndex = this.dockTabs.indexOf(fromId);
    const toIndex = this.dockTabs.indexOf(toId);
    if (fromIndex < 0 || toIndex < 0 || fromIndex === toIndex) return;
    const next = [...this.dockTabs];
    const [moved] = next.splice(fromIndex, 1);
    if (!moved) return;
    next.splice(toIndex, 0, moved);
    this.dockTabs = next;
    this.persistDock();
  }

  toggleDockOpen(): void {
    if (this.dockOpen) {
      this.dockOpen = false;
      this.dockMaximized = false;
    } else {
      this.dockOpen = true;
      if (this.dockTabs.length > 0 && !this.activeDockTab) {
        this.activeDockTab = this.dockTabs[0] ?? null;
      }
      if (this.activeDockTab && !this.mountedDockTabs.includes(this.activeDockTab)) {
        this.mountedDockTabs = [...this.mountedDockTabs, this.activeDockTab];
      }
    }
    this.persistDock();
  }

  toggleDockMaximized(): void {
    if (!this.dockOpen || !this.activeDockTab) return;
    this.dockMaximized = !this.dockMaximized;
  }

  setLayout(next: WorkspaceLayout, canSplit = true): void {
    if (this.layout === next) return;
    this.layout = next;
    if (next === "split") {
      if (isDockSurface(this.surface)) {
        this.openInDock(this.surface);
        this.surface = "thread";
      } else if (canSplit && this.dockTabs.length === 0) {
        this.openInDock(this.panel);
      } else if (this.dockTabs.length > 0) {
        this.dockOpen = true;
        if (!this.activeDockTab) this.activeDockTab = this.dockTabs[0] ?? null;
        if (this.activeDockTab && !this.mountedDockTabs.includes(this.activeDockTab)) {
          this.mountedDockTabs = [...this.mountedDockTabs, this.activeDockTab];
        }
        this.persistDock();
      }
    } else {
      if (this.dockOpen && this.activeDockTab) {
        this.surface = this.activeDockTab;
        if (isStandardTab(this.activeDockTab)) this.panel = this.activeDockTab;
      } else {
        this.surface = "thread";
      }
      this.dockMaximized = false;
    }
    writeStoredWorkspaceLayout(next);
    trackUiAction("split_toggle", this.layout);
  }

  toggleSplit(canSplit = true): void {
    this.setLayout(this.layout === "split" ? "focus" : "split", canSplit);
  }

  reconcile(validSubagents: ReadonlySet<string>, validModules: ReadonlySet<string>): void {
    const valid = (surface: WorkspaceSurface): boolean => {
      if (surface === "chats") return validSubagents.size > 0;
      if (surface.startsWith("subagent:")) return validSubagents.has(surface.slice(9));
      if (surface.startsWith("module:")) return validModules.has(surface.slice(7));
      return true;
    };
    if (!valid(this.surface)) this.surface = "thread";
    const nextTabs = this.dockTabs.filter(valid);
    if (nextTabs.length !== this.dockTabs.length) {
      this.dockTabs = nextTabs;
      this.mountedDockTabs = this.mountedDockTabs.filter(valid);
      if (this.activeDockTab && !nextTabs.includes(this.activeDockTab)) {
        this.activeDockTab = nextTabs[0] ?? null;
      }
      if (nextTabs.length === 0) {
        this.dockOpen = false;
        this.dockMaximized = false;
      }
      this.persistDock();
    }
  }
}
