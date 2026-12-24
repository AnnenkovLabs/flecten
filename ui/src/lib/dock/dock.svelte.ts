import { getContext, setContext } from "svelte";
import type { AtlasStore } from "../atlas/store.svelte";
import { fuzzyScore } from "../composer/mentions";
import { splitPath } from "../file-text";
import { t } from "../i18n.svelte";
import type { IconName } from "../icons";
import { isDirty } from "../ide-document";
import type { RunStore } from "../run.svelte";
import { uniqueId } from "../run-helpers";
import type { Workspace } from "../workspace.svelte";
import type { DockSurfaceDescriptor, HeaderTab } from "../workspace-surfaces";
import {
  atlasTab,
  type DockSurfaceId,
  type ItemKind,
  type ItemTab,
  isItemTab,
  isTerminalTab,
  parseAtlasKey,
  parseItem,
} from "./surface-id";

const dockKey = Symbol("dock");
/** Results of one kind: enough to find a thing by a few letters, short enough to scan. */
const RESULTS_PER_KIND = 6;

export interface DockResult {
  id: ItemTab;
  kind: ItemKind;
  label: string;
  /** The folder of a file, the space of a page. */
  detail?: string;
  icon: IconName;
}

export interface DockPlace {
  /** Whether the panel can stand beside the conversation now. */
  split(): boolean;
  canSplit(): boolean;
  phone(): boolean;
  /** The panels of this chat: changes, history, subagents and the rest. */
  panels(): readonly DockSurfaceDescriptor[];
  /** Whether this chat has a browser open. */
  hasBrowser(): boolean;
  /** Brings the chats in front of whatever covers them. */
  reveal(): void | Promise<void>;
}

/** What can be opened as a tab beside the conversation, and what the open tabs are called. */
export class Dock {
  /** The page of a new tab: a search field with everything that can be opened. */
  launcher = $state(false);
  /** Chats the list has held since it loaded: only those can be told as deleted. */
  #listed = new Set<string>();

  constructor(
    readonly run: RunStore,
    readonly workspace: Workspace,
    readonly atlas: AtlasStore,
    readonly place: DockPlace,
  ) {}

  /**
   * Ids that exist, for closing the tabs of what is gone. A chat counts as gone only after the list
   * held it: a list still loading, or a new chat without a message yet, closes nothing.
   */
  known(): { terminals: ReadonlySet<string>; chats?: ReadonlySet<string> } {
    const { run, workspace } = this;
    const terminals = new Set(run.terminals.tabs.map((tab) => tab.id));
    if (run.connection !== "ready") {
      this.#listed.clear();
      return { terminals };
    }
    const chats = new Set(run.sessions.map((session) => session.id));
    for (const id of chats) this.#listed.add(id);
    for (const tab of workspace.dockTabs) {
      const item = parseItem(tab);
      if (item?.kind === "chat" && !this.#listed.has(item.key)) chats.add(item.key);
    }
    return { terminals, chats };
  }

  /** The item tabs as a row shows them: files of one name tell their folders apart. */
  items(): DockSurfaceDescriptor[] {
    const items = this.workspace.dockTabs.filter(isItemTab).map((id) => this.describe(id));
    return items.map((item) => {
      const parsed = parseItem(item.id);
      const twin = (other: DockSurfaceDescriptor) =>
        other !== item && other.label === item.label && parseItem(other.id)?.kind === "file";
      if (parsed?.kind !== "file" || !items.some(twin)) return item;
      const folder = splitPath(splitPath(parsed.key).dir.slice(0, -1)).name;
      return folder ? { ...item, detail: folder } : item;
    });
  }

  /** The row of the focus layout: the conversation, the panels of the chat, then the item tabs. */
  headerTabs(): HeaderTab[] {
    const { surface } = this.workspace;
    // Git and a browser that is not open yet are reached another way until they are on screen.
    const panels = this.place
      .panels()
      .filter(
        (panel) =>
          panel.id === surface ||
          (panel.id !== "git" && (panel.id !== "browser" || this.place.hasBrowser())),
      );
    return [
      { id: "thread", label: t("Conversation") },
      ...panels.filter((panel) => panel.id === "chats"),
      ...panels.filter((panel) => panel.id !== "chats"),
      ...this.items().filter((item) => !isTerminalTab(item.id)),
    ];
  }

  describe(id: ItemTab): DockSurfaceDescriptor {
    const { kind, key } = parseItem(id) as { kind: ItemKind; key: string };
    const { run } = this;
    switch (kind) {
      case "file": {
        const document = run.ide.tabs.find((tab) => tab.path === key);
        return {
          id,
          label: splitPath(key).name,
          icon: "file",
          tooltip: key,
          ...(document && isDirty(document) ? { unsaved: true } : {}),
        };
      }
      case "chat": {
        const running = run.isRunning(key);
        return {
          id,
          label: run.sessions.find((session) => session.id === key)?.title || t("New chat"),
          icon: "chat",
          ...(running ? { state: "running" as const, status: t("Working") } : {}),
        };
      }
      case "atlas": {
        const { space, path } = parseAtlasKey(key);
        const entry = this.atlas.all.find((page) => page.space === space && page.path === path);
        return { id, label: entry?.title ?? splitPath(path).name, icon: "book" };
      }
      case "terminal": {
        const tab = run.terminals.tabs.find((terminal) => terminal.id === key);
        return {
          id,
          label: tab ? run.terminals.displayTitle(tab) : t("Terminal"),
          icon: "terminal",
          ...(tab ? { tooltip: tab.cwd } : {}),
          ...(tab && !tab.running ? { status: t("Exited") } : {}),
        };
      }
    }
  }

  /** Everything that fits the query, best first inside each kind. */
  search(query: string): DockResult[] {
    const { run, atlas } = this;
    const term = query.trim();
    const pick = (results: DockResult[], text: (result: DockResult) => string): DockResult[] => {
      if (!term) return results.slice(0, RESULTS_PER_KIND);
      return results
        .flatMap((result) => {
          const score = fuzzyScore(term, text(result));
          return score === null ? [] : [{ result, score }];
        })
        .sort((a, b) => b.score - a.score)
        .slice(0, RESULTS_PER_KIND)
        .map(({ result }) => result);
    };
    const chats = run.sessions
      .filter((session) => session.id !== run.activeTask)
      .map(
        (session): DockResult => ({
          id: `chat:${session.id}`,
          kind: "chat",
          label: session.title || t("New chat"),
          icon: "chat",
        }),
      );
    const pages = atlas.pages.map(
      (page): DockResult => ({
        id: atlasTab(page.space, page.path),
        kind: "atlas",
        label: page.title,
        detail: atlas.name(page.space),
        icon: "book",
      }),
    );
    const files = term
      ? run.files.map((path): DockResult => {
          const { name, dir } = splitPath(path);
          const detail = dir.slice(0, -1);
          return { id: `file:${path}`, kind: "file", label: name, detail, icon: "file" };
        })
      : [];
    const terminals = run.terminals.tabs.map(
      (tab): DockResult => ({
        id: `terminal:${tab.id}`,
        kind: "terminal",
        label: run.terminals.displayTitle(tab),
        detail: tab.cwd,
        icon: "terminal",
      }),
    );
    const byLabel = (result: DockResult) => result.label;
    return [
      ...pick(chats, byLabel),
      ...pick(files, (result) => result.id.slice(5)),
      ...pick(pages, byLabel),
      ...pick(terminals, byLabel),
    ];
  }

  /** Lists the launcher needs and nobody may have asked for yet. */
  load(): void {
    void this.run.loadFiles();
    if (Object.keys(this.atlas.trees).length === 0) void this.atlas.load();
  }

  open(id: DockSurfaceId, preview = false): void {
    this.launcher = false;
    if (this.place.split()) {
      this.workspace.openInDock(id, preview);
      return;
    }
    const item = parseItem(id);
    if (item?.kind === "terminal") this.run.terminals.select(item.key);
    this.workspace.select(id);
  }

  /** Beside the conversation when there is room, over it when there is none. */
  async openBeside(id: DockSurfaceId): Promise<void> {
    await this.place.reveal();
    if (this.place.canSplit()) {
      // The row holds the tab before the layout changes, so no default panel opens with it.
      this.workspace.openInDock(id);
      this.workspace.setLayout("split");
    }
    this.open(id);
  }

  /** Not for the chat on screen, not on a phone, and only next to a conversation. */
  canOpenBeside(sessionId: string): boolean {
    const { run } = this;
    const talking = run.view.thread.items.length > 0 || Boolean(run.view.live);
    return !this.place.phone() && talking && sessionId !== run.activeTask;
  }

  /** The page of a new tab, in a panel that is shown if it was hidden. */
  newTab(): void {
    if (this.place.split() && !this.workspace.dockOpen) this.workspace.toggleDockOpen();
    this.launcher = true;
  }

  closeActive(): void {
    const { workspace } = this;
    if (this.place.split()) {
      const active = workspace.activeDockTab;
      if (workspace.dockOpen && active) workspace.closeDockTab(active);
      return;
    }
    const { surface } = workspace;
    if (surface === "thread") return;
    if (isItemTab(surface)) workspace.closeDockTab(surface);
    else if (surface === "git" || surface === "pull") {
      workspace.closeDockTab(surface);
      workspace.select("thread");
    }
  }

  reopen(): void {
    this.workspace.reopenDockTab(this.place.split());
  }

  cycle(step: 1 | -1): void {
    if (this.place.split()) {
      this.workspace.cycleDockTab(step);
      return;
    }
    const ids = this.headerTabs().map((tab) => tab.id);
    const index = ids.indexOf(this.workspace.surface);
    const next = ids[(index + step + ids.length) % ids.length];
    if (next) this.workspace.select(next);
  }

  /** Files clicked in a conversation: false leaves them to the viewer over the window. */
  openFile(path: string, line?: number): boolean {
    if (this.place.phone() || !this.place.split()) return false;
    void this.run.ide.openAt(path, line);
    this.open(`file:${path}`, true);
    return true;
  }

  async newTerminal(): Promise<void> {
    const tab = await this.run.terminals.create();
    if (tab) this.open(`terminal:${tab.id}`);
  }

  newChat(): void {
    this.open(`chat:${uniqueId("s")}`);
  }
}

export function provideDock(dock: Dock): Dock {
  return setContext(dockKey, dock);
}

/** Absent on screens without a workspace, such as Lines. */
export function useDock(): Dock | undefined {
  return getContext<Dock | undefined>(dockKey);
}
