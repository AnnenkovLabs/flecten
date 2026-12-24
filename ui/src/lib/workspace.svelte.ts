import { z } from "zod";
import {
  type DockSurfaceId,
  isDockSurface,
  isItemTab,
  isStandardTab,
  isStoredTab,
  isTerminalTab,
  storedTabSchema,
  type WorkspaceSurface,
} from "./dock/surface-id";
import { trackUiAction } from "./telemetry";
import type { TabId } from "./types";

export type { DockSurfaceId, WorkspaceSurface } from "./dock/surface-id";
export type WorkspaceLayout = "focus" | "split";

export const WORKSPACE_LAYOUT_KEY = "flecten.workspace-layout";
export const WORKSPACE_DOCK_KEY = "flecten.workspace-dock";
export const WORKSPACE_LAYOUT_EVENT = "flecten:workspace-layout";

const layoutSchema = z.enum(["focus", "split"]);
const dockStorageSchema = z.object({
  open: z.boolean(),
  tabs: z.array(z.unknown()).max(200),
  active: z.string().nullable(),
});
/** How many closed tabs can be brought back. */
const CLOSED_LIMIT = 20;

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
  /** A file looked at in passing: the next one takes its place until this one is kept. */
  previewTab = $state<DockSurfaceId | null>(null);
  /** Tabs belong to the project whose files and chats they show. */
  #project: string | null = null;
  #closed: DockSurfaceId[] = [];

  get #dockKey(): string {
    return this.#project ? `${WORKSPACE_DOCK_KEY}:${this.#project}` : WORKSPACE_DOCK_KEY;
  }

  /** Puts back the tabs this project was left with. */
  enterProject(project: string): void {
    if (this.#project === project) return;
    this.#project = project;
    let stored: string | null = null;
    try {
      stored = localStorage.getItem(this.#dockKey);
    } catch {
      /* Optional preference storage. */
    }
    this.#closed = [];
    this.previewTab = null;
    if (this.surface !== "thread" && !isStandardTab(this.surface)) this.surface = "thread";
    this.dockMaximized = false;
    if (stored !== null) {
      this.dockTabs = [];
      this.mountedDockTabs = [];
      this.activeDockTab = null;
      this.dockOpen = false;
      this.restore(this.layout, stored);
      return;
    }
    // A project opened for the first time starts from the general panels in use.
    this.dockTabs = this.dockTabs.filter(isStandardTab);
    this.#settle();
  }

  restore(layoutValue: unknown, dockValue?: unknown): void {
    const parsed = layoutSchema.safeParse(layoutValue);
    if (parsed.success) this.layout = parsed.data;
    if (typeof dockValue === "string") {
      try {
        const parsedDock = dockStorageSchema.safeParse(JSON.parse(dockValue));
        if (parsedDock.success) {
          const tabs = parsedDock.data.tabs.flatMap((tab) => {
            const parsed = storedTabSchema.safeParse(tab);
            return parsed.success ? [parsed.data] : [];
          });
          this.dockTabs = [...new Set(tabs)];
          this.activeDockTab =
            this.dockTabs.find((tab) => tab === parsedDock.data.active) ?? this.dockTabs[0] ?? null;
          this.dockOpen = parsedDock.data.open && this.dockTabs.length > 0;
          if (this.activeDockTab) {
            if (isStandardTab(this.activeDockTab)) this.panel = this.activeDockTab;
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
      const tabs = this.dockTabs.filter(isStoredTab);
      const active = tabs.find((tab) => tab === this.activeDockTab) ?? tabs[0] ?? null;
      localStorage.setItem(
        this.#dockKey,
        JSON.stringify({ open: this.dockOpen && tabs.length > 0, tabs, active }),
      );
    } catch {
      /* Optional preference storage. */
    }
  }

  /** Over the full width every terminal stands on one page, in its list. */
  select(target: WorkspaceSurface, splitActive = false): void {
    const surface = !splitActive && isTerminalTab(target) ? "terminal" : target;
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
    if (isDockSurface(surface) && isItemTab(surface)) {
      this.#mount(surface);
      this.persistDock();
    }
  }

  #mount(surface: DockSurfaceId): void {
    if (!this.dockTabs.includes(surface)) this.dockTabs = [...this.dockTabs, surface];
    if (!this.mountedDockTabs.includes(surface))
      this.mountedDockTabs = [...this.mountedDockTabs, surface];
    this.#closed = this.#closed.filter((id) => id !== surface);
  }

  /** A preview reuses the last preview's place and leaves a tab that is already open as it is. */
  openInDock(surface: DockSurfaceId, preview = false): void {
    if (!preview) this.keepDockTab(surface);
    else if (!this.dockTabs.includes(surface)) {
      if (this.previewTab) this.renameDockTab(this.previewTab, surface);
      this.previewTab = surface;
    }
    this.#mount(surface);
    this.activeDockTab = surface;
    this.dockOpen = true;
    if (isStandardTab(surface)) this.panel = surface;
    this.persistDock();
  }

  keepDockTab(surface: DockSurfaceId): void {
    if (this.previewTab === surface) this.previewTab = null;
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

  closeDockTab(surface: DockSurfaceId): void {
    const index = this.dockTabs.indexOf(surface);
    if (index < 0) return;
    this.#closed = [...this.#closed.filter((id) => id !== surface), surface].slice(-CLOSED_LIMIT);
    this.dockTabs = this.dockTabs.filter((id) => id !== surface);
    const next = this.dockTabs[index] ?? this.dockTabs[index - 1] ?? null;
    if (this.surface === surface) this.surface = "thread";
    this.#settle(next);
  }

  get canReopen(): boolean {
    return this.#closed.length > 0;
  }

  /** Brings back the tab closed last; false when there is none. */
  reopenDockTab(splitActive: boolean): boolean {
    const surface = this.#closed.pop();
    if (!surface) return false;
    this.select(surface, splitActive);
    return true;
  }

  /** The next or previous tab of the dock, around the ends. */
  cycleDockTab(step: 1 | -1): void {
    const count = this.dockTabs.length;
    const index = this.activeDockTab ? this.dockTabs.indexOf(this.activeDockTab) : -1;
    const next = this.dockTabs[(index + step + count) % count];
    if (next) this.openInDock(next, true);
  }

  /** A renamed file or page keeps its place in the row. */
  renameDockTab(from: DockSurfaceId, to: DockSurfaceId): void {
    if (from === to || !this.dockTabs.includes(from)) return;
    const swap = (ids: DockSurfaceId[]) => [...new Set(ids.map((id) => (id === from ? to : id)))];
    this.dockTabs = swap(this.dockTabs);
    this.mountedDockTabs = swap(this.mountedDockTabs);
    if (this.activeDockTab === from) this.activeDockTab = to;
    if (this.surface === from) this.surface = to;
    if (this.previewTab === from) this.previewTab = to;
    this.persistDock();
  }

  /** Drops what points at a tab that is gone, then stores the row. */
  #settle(next: DockSurfaceId | null = this.dockTabs[0] ?? null): void {
    this.mountedDockTabs = this.mountedDockTabs.filter((id) => this.dockTabs.includes(id));
    if (this.activeDockTab && !this.dockTabs.includes(this.activeDockTab)) {
      this.activeDockTab = next;
      if (next && this.dockOpen) this.#mount(next);
    }
    if (this.previewTab && !this.dockTabs.includes(this.previewTab)) this.previewTab = null;
    if (this.dockTabs.length === 0) {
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
        // The terminal page came from the tab of one terminal: go back to that tab.
        const tab = this.activeDockTab;
        const back = this.surface === "terminal" && tab && isTerminalTab(tab);
        this.openInDock(back ? tab : this.surface);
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
        this.select(this.activeDockTab);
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

  /** Closes tabs whose subagent, module, terminal or chat is gone. Unknown sets are still loading. */
  reconcile(
    validSubagents: ReadonlySet<string>,
    validModules: ReadonlySet<string>,
    items: { terminals?: ReadonlySet<string>; chats?: ReadonlySet<string> } = {},
  ): void {
    const valid = (surface: WorkspaceSurface): boolean => {
      if (surface === "chats") return validSubagents.size > 0;
      if (surface.startsWith("subagent:")) return validSubagents.has(surface.slice(9));
      if (surface.startsWith("module:")) return validModules.has(surface.slice(7));
      if (surface.startsWith("terminal:")) return items.terminals?.has(surface.slice(9)) ?? true;
      if (surface.startsWith("chat:")) return items.chats?.has(surface.slice(5)) ?? true;
      return true;
    };
    if (!valid(this.surface)) this.surface = "thread";
    const nextTabs = this.dockTabs.filter(valid);
    if (nextTabs.length === this.dockTabs.length) return;
    this.dockTabs = nextTabs;
    this.#settle();
  }
}
