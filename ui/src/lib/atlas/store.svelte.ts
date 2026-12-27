import { AtlasChangedSchema, type AtlasEntry, type AtlasTree } from "../../../../shared/atlas";
import { onAgentEvent } from "../desktop";
import { i18n, t } from "../i18n.svelte";
import { createKanbanRuntime } from "../kanban/host";
import { phone } from "../phone.svelte";
import type { RunStore } from "../run.svelte";
import { server } from "../server/store.svelte";
import { toast } from "../toast.svelte";
import { type AtlasSpace, api } from "./api";
import { BoardFiles, migrate } from "./boards";
import { AtlasChat } from "./chat.svelte";
import { DocumentBuffer } from "./document.svelte";
import { PageChrome } from "./editor-chrome.svelte";
import { newPage } from "./frontmatter";
import { resolvePage, wikiParts } from "./links";
import { type AtlasNode, buildTree, freePath, keyOf, parentDir, safeName, UNTITLED } from "./tree";

export const atlasKey = Symbol("atlas");
export type View = "home" | "doc" | "board" | "roadmap" | "memory" | "trash";
/** What the view that is about to open should put the caret in. */
export type Intent = "title" | "body" | "due";
export interface Draft {
  space?: AtlasSpace;
  /** The folder the page goes into. */
  dir?: string;
  /** The folder node this page is for: its name is fixed. */
  node?: string;
  title?: string;
  type?: "page" | "milestone";
  intent?: Intent;
}

export class AtlasStore {
  space = $state<AtlasSpace>("project");
  view = $state<View>("home");
  #trees = $state<Partial<Record<AtlasSpace, AtlasTree>>>({});
  spaces = $derived.by<AtlasSpace[]>(() => [
    ...(this.run.info?.projectRoot === null
      ? ["personal" as const]
      : (["project", "personal"] as const)),
    ...(server.linked ? ["server" as const] : []),
  ]);
  /** Every entry of every space, the space in view first. */
  all = $derived(
    [this.space, ...this.spaces.filter((s) => s !== this.space)].flatMap((space) =>
      (this.trees[space]?.entries ?? []).map((entry) => ({ ...entry, space })),
    ),
  );
  pages = $derived(this.all.filter((e) => e.kind === "page"));
  milestones = $derived(this.pages.filter((e) => e.type === "milestone"));
  forest = $derived.by(() => {
    const forest: Partial<Record<AtlasSpace, AtlasNode[]>> = {};
    for (const space of this.spaces)
      forest[space] = buildTree(this.trees[space]?.entries ?? [], i18n.locale);
    return forest;
  });
  doc = $state<DocumentBuffer>();
  /** Where the open draft will be written. */
  place = $state.raw<{ dir: string; node?: string }>({ dir: "" });
  board = $state<string>();
  boardReady = $state(false);
  boardIcon = $state("");
  intent = $state<Intent>();
  /** The tree node on screen. */
  current = $derived(
    this.view === "board"
      ? this.board
      : this.view === "doc" && this.doc
        ? this.doc.fresh
          ? this.place.node
          : keyOf(this.doc.location.path)
        : undefined,
  );
  error = $state("");
  drawer = $state(false);
  collapsed = $state(false);
  searching = $state(false);
  readonly kanban;
  readonly chat: AtlasChat;
  readonly chrome = new PageChrome();
  #boards: BoardFiles;
  #open = 0;
  /** The last request for a tree: an older answer is dropped, and its caller waits for this one. */
  #newest: Partial<Record<AtlasSpace, Promise<void>>> = {};
  #migrated = false;
  /** `host` is the screen's store: a page open elsewhere reads its trees and shares its chat links. */
  constructor(
    readonly run: RunStore,
    readonly show: (id?: string) => void,
    readonly host?: AtlasStore,
  ) {
    this.kanban = createKanbanRuntime(run, show);
    this.chat = host?.chat ?? new AtlasChat(run, show, this.fail);
    this.#boards = new BoardFiles(
      this.kanban,
      () => run.info?.cwd,
      this.fail,
      () => this.boardIcon,
    );
  }
  get trees(): Partial<Record<AtlasSpace, AtlasTree>> {
    return this.host?.trees ?? this.#trees;
  }
  set trees(value) {
    this.#trees = value;
  }
  fail = (error: unknown) => {
    this.error = String(error);
  };
  name(space: AtlasSpace) {
    if (space === "server") return t("Server");
    if (space === "personal") return t("Personal");
    const root = this.run.info?.projectRoot?.split("\\").join("/").split("/");
    return root?.filter(Boolean).at(-1) ?? t("Project");
  }
  entries(space: AtlasSpace): AtlasEntry[] {
    return this.trees[space]?.entries ?? [];
  }
  connect() {
    return onAgentEvent((event) => {
      if (event.type === "status") {
        if (!this.#migrated && !this.host) {
          this.#migrated = true;
          void migrate().catch(this.fail);
        }
        if (event.projectRoot === null && !this.host) this.space = "personal";
      }
      if (event.type === "session.started" && !event.internal && !this.host)
        this.chat.started(event.sessionId);
      if (event.type === "project.changed") {
        if (this.doc?.dirty)
          void this.doc.rescue().then((copied) => {
            if (copied) toast.show(t("Unsaved text was saved to your personal pages"));
          }, this.fail);
        this.chat.reset();
        delete this.#newest.project;
        delete this.#newest.personal;
        this.#reset("home");
        this.trees = {};
        this.space = "project";
      }
      if (event.type !== "atlas.changed") return;
      const { space, paths } = AtlasChangedSchema.parse(event);
      if (!this.spaces.includes(space)) return;
      if (!this.host) void this.refresh(space);
      if (space !== this.space) return;
      if (this.view === "board" && this.board) void this.#loadBoard(space, this.board);
      const doc = this.doc;
      if (!doc || doc.fresh || doc.moving) return;
      const own = doc.location.path;
      // A renamed or removed folder is reported by its own path.
      if (!paths.length || paths.some((p) => p === own || own.startsWith(`${p}/`)))
        void doc.reload();
      else if (!own.endsWith(".canvas")) doc.touched();
    });
  }
  async refresh(space: AtlasSpace): Promise<void> {
    if (this.host) return this.host.refresh(space);
    if (space === "server" && !server.online) return;
    const pull = async (): Promise<void> => {
      try {
        const tree = await api("atlas.tree", { space });
        if (this.#newest[space] !== mine) return this.#newest[space];
        this.trees[space] = tree;
      } catch (error) {
        this.fail(error);
      }
    };
    const mine = pull();
    this.#newest[space] = mine;
    return mine;
  }
  async load() {
    await Promise.all(this.spaces.map((s) => this.refresh(s)));
  }
  toggleNav() {
    if (phone.current) this.drawer = !this.drawer;
    else this.collapsed = !this.collapsed;
  }
  #reset(view: View) {
    this.#open++;
    this.doc?.dispose();
    this.doc = undefined;
    this.board = undefined;
    this.boardReady = false;
    this.intent = undefined;
    this.view = view;
    this.drawer = this.searching = false;
    this.error = "";
  }
  async leave(view: View) {
    // A title still being typed commits on blur, before the page is left.
    const focused = globalThis.document?.activeElement;
    if (focused instanceof HTMLTextAreaElement && focused.dataset.atTitle !== undefined)
      focused.blur();
    if (this.doc && !(await this.doc.flush())) {
      this.drawer = false;
      return false;
    }
    this.#reset(view);
    return true;
  }
  async go(view: "home" | "roadmap" | "memory" | "trash") {
    await this.leave(view);
  }
  async open(entry: AtlasEntry, space = this.space, intent?: Intent) {
    if (!(await this.leave(entry.kind === "board" ? "board" : "doc"))) return;
    const generation = this.#open;
    this.intent = intent;
    this.space = space;
    if (entry.kind === "board") {
      this.board = entry.path;
      await this.#loadBoard(space, entry.path);
      return;
    }
    try {
      const data = await api("atlas.read", { space, path: entry.path });
      if (generation !== this.#open) return;
      this.place = { dir: parentDir(entry.path) };
      this.doc = new DocumentBuffer(data, entry.title, () => void this.refresh(space), space);
      if (entry.kind === "page" || entry.kind === "canvas") void this.doc.suggestions();
    } catch (error) {
      this.fail(error);
    }
  }
  openNode(node: AtlasNode, space: AtlasSpace) {
    if (node.kind !== "folder") return this.open(node.entry, space);
    return this.draft({ space, dir: parentDir(node.key), node: node.key, title: node.title });
  }
  /** A page that is on screen at once and on disk after its first edit. */
  async draft({ space = this.space, dir = "", node, title, type = "page", intent }: Draft = {}) {
    if (!(await this.leave("doc"))) return;
    const generation = this.#open;
    if (!this.trees[space]) await this.refresh(space);
    if (generation !== this.#open) return;
    this.space = space;
    this.place = node ? { dir, node } : { dir };
    this.intent = intent ?? (node ? undefined : "title");
    const data = {
      space,
      path: "",
      text: newPage(title ?? UNTITLED, type),
      revision: "",
      backlinks: [],
      outdated: [],
      proposals: 0,
    };
    this.doc = new DocumentBuffer(
      data,
      title ?? UNTITLED,
      () => void this.refresh(space),
      space,
      (name, taken) =>
        this.place.node
          ? `${this.place.node}.md`
          : freePath(this.place.dir, safeName(name), ".md", [
              ...this.entries(space).map((e) => e.path),
              ...taken,
            ]),
    );
  }
  async #loadBoard(space: AtlasSpace, path: string) {
    const generation = this.#open;
    try {
      const board = await this.#boards.load(space, path);
      if (!board || generation !== this.#open) return;
      this.boardIcon = board.icon ?? "";
      this.boardReady = true;
      if (board.damaged)
        this.error = t("These task files could not be read: {0}", [board.damaged.join(", ")]);
    } catch (error) {
      this.fail(error);
    }
  }
  /** The first board there is, or the empty state that offers one. */
  async openBoards() {
    if (this.spaces.some((space) => !this.trees[space])) await this.load();
    const board = this.all.find((e) => e.kind === "board");
    if (board) await this.open(board, board.space);
    else await this.leave("board");
  }
  async link(target: string) {
    const page = resolvePage(this.pages, target);
    const entry = page ?? this.all.find((e) => e.path === target && e.kind !== "folder");
    if (entry) return this.open(entry, entry.space);
    const { named } = wikiParts(target);
    // `C#` is a name; only a mark with text after it starts a section.
    const hash = named.indexOf("#");
    const path = hash > 0 && hash < named.length - 1 ? named.slice(0, hash) : named;
    const title = path.slice(path.lastIndexOf("/") + 1);
    await this.draft({ dir: parentDir(path), title, intent: "body" });
    await this.doc?.flush(true);
  }
}
