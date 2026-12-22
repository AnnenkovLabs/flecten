import { AtlasChangedSchema, type AtlasEntry, type AtlasTree } from "../../../../shared/atlas";
import { onAgentEvent } from "../desktop";
import { createKanbanRuntime } from "../kanban/host";
import { phone } from "../phone.svelte";
import type { RunStore } from "../run.svelte";
import { server } from "../server/store.svelte";
import { type AtlasSpace, api } from "./api";
import { BoardFiles, migrate, newBoard } from "./boards";
import { AtlasChat } from "./chat.svelte";
import { DocumentBuffer } from "./document.svelte";
import { newPage } from "./frontmatter";
import { resolvePage } from "./links";

export const atlasKey = Symbol("atlas");
export const kinds = ["page", "spec", "plan", "milestone", "board", "canvas"] as const;
export type NewKind = (typeof kinds)[number];
export type Section = "pages" | "boards" | "roadmap" | "unfinished" | "memory";
export class AtlasStore {
  space = $state<AtlasSpace>("project");
  section = $state<Section>("pages");
  trees = $state<Partial<Record<AtlasSpace, AtlasTree>>>({});
  tree = $derived(this.trees[this.space]);
  spaces = $derived.by<AtlasSpace[]>(() => [
    ...(this.run.info?.projectRoot === null
      ? ["personal" as const]
      : (["project", "personal"] as const)),
    ...(server.linked ? ["server" as const] : []),
  ]);
  pages = $derived(
    [this.space, ...this.spaces.filter((s) => s !== this.space)].flatMap((space) =>
      (this.trees[space]?.entries ?? [])
        .filter((e) => e.kind === "page")
        .map((e) => ({ ...e, space })),
    ),
  );
  entries = $derived(this.tree?.entries ?? []);
  boards = $derived(this.entries.filter((e) => e.kind === "board"));
  milestones = $derived(this.entries.filter((e) => e.type === "milestone"));
  selected = $state.raw<AtlasEntry>();
  doc = $state<DocumentBuffer>();
  boardReady = $state(false);
  createKind = $state<NewKind>();
  error = $state("");
  drawer = $state(false);
  collapsed = $state(false);
  quick = $state(false);
  inspector = $state(localStorage.getItem("flecten.atlas.inspector") !== "closed");
  sheet = $state(false);
  readonly kanban;
  readonly chat;
  #boards: BoardFiles;
  #open = 0;
  #generation = { project: 0, personal: 0, server: 0 };
  #migrated = false;
  constructor(
    readonly run: RunStore,
    show: (id?: string) => void,
  ) {
    this.kanban = createKanbanRuntime(run, show);
    this.chat = new AtlasChat(run, show, this.fail);
    this.#boards = new BoardFiles(this.kanban, () => run.info?.cwd, this.fail);
  }
  fail = (error: unknown) => {
    this.error = String(error);
  };
  connect() {
    return onAgentEvent((event) => {
      if (event.type === "status") {
        if (!this.#migrated) {
          this.#migrated = true;
          void migrate().catch(this.fail);
        }
        if (event.projectRoot === null) this.space = "personal";
      }
      if (event.type === "session.started" && !event.internal) this.chat.started(event.sessionId);
      if (event.type === "project.changed") {
        this.chat.reset();
        this.#open++;
        this.#generation.project++;
        this.#generation.personal++;
        this.doc?.dispose();
        this.trees = {};
        this.selected = undefined;
        this.doc = undefined;
        this.space = "project";
        this.section = "pages";
      }
      if (event.type !== "atlas.changed") return;
      const { space, paths } = AtlasChangedSchema.parse(event);
      if (!this.spaces.includes(space)) return;
      void this.refresh(space);
      if (space !== this.space) return;
      if (this.selected?.kind === "board")
        void this.#boards.load(space, this.selected.path).catch(this.fail);
      const own = this.doc?.location.path;
      // A renamed or removed folder is reported by its own path.
      if (own && (!paths.length || paths.some((p) => p === own || own.startsWith(`${p}/`))))
        void this.doc?.reload();
      else if (this.selected?.kind === "page") this.doc?.touched();
    });
  }
  async refresh(space: AtlasSpace) {
    if (space === "server" && !server.online) return;
    const gen = ++this.#generation[space];
    try {
      const tree = await api("atlas.tree", { space });
      if (gen === this.#generation[space]) this.trees[space] = tree;
    } catch (error) {
      this.fail(error);
    }
  }
  async load() {
    await Promise.all(this.spaces.map((s) => this.refresh(s)));
  }
  toggleNav() {
    if (phone.current) this.drawer = !this.drawer;
    else this.collapsed = !this.collapsed;
  }
  toggleInspector() {
    if (phone.current) this.sheet = !this.sheet;
    else {
      this.inspector = !this.inspector;
      localStorage.setItem("flecten.atlas.inspector", this.inspector ? "open" : "closed");
    }
  }
  async leave() {
    if (this.doc && !(await this.doc.flush())) {
      this.drawer = false;
      return false;
    }
    this.#open++;
    this.selected = undefined;
    this.doc = undefined;
    this.boardReady = false;
    this.drawer = this.sheet = this.quick = false;
    this.error = "";
    return true;
  }
  async go(section: Section, space = this.space) {
    if (!(await this.leave())) return;
    this.space = space;
    this.section = section;
    if (!this.tree) await this.refresh(space);
    if (this.section !== section || this.space !== space || this.selected) return;
    const entry =
      section === "boards"
        ? this.boards[0]
        : section === "pages"
          ? this.entries.find((e) => e.kind === "page" || e.kind === "canvas")
          : undefined;
    if (entry) await this.open(entry);
  }
  async open(entry: AtlasEntry, space = this.space) {
    if (!(await this.leave())) return;
    const generation = this.#open;
    this.space = space;
    this.section = entry.kind === "board" ? "boards" : "pages";
    this.selected = entry;
    try {
      if (entry.kind === "board") {
        await this.#boards.load(space, entry.path);
        if (generation === this.#open) this.boardReady = true;
      } else {
        const data = await api("atlas.read", { space, path: entry.path });
        if (generation !== this.#open) return;
        this.doc = new DocumentBuffer(data, entry.title, () => void this.refresh(space), space);
        if (entry.kind === "page") void this.doc.suggestions();
      }
    } catch (error) {
      this.fail(error);
    }
  }
  link(target: string) {
    const page = resolvePage(this.pages, target);
    if (page) void this.open(page, page.space);
    else void this.create("page", target);
  }
  async create(kind: NewKind, title: string) {
    const space = this.space;
    const path =
      kind === "board"
        ? `boards/${title}`
        : kind === "canvas"
          ? `${title}.canvas`
          : title.endsWith(".md")
            ? title
            : `${title}.md`;
    try {
      if (kind === "board") {
        if (this.entries.some((e) => e.path === path)) throw new Error("exists");
        await api("atlas.board.save", { space, path, board: newBoard(title) });
      } else {
        const text =
          kind === "canvas" ? JSON.stringify({ nodes: [], edges: [] }) : newPage(title, kind);
        await api("atlas.write", { space, path, text, expectedRevision: null });
      }
      this.createKind = undefined;
      await this.refresh(space);
      const entry = this.entries.find((e) => e.path === path);
      if (entry) await this.open(entry, space);
    } catch (error) {
      this.fail(error);
    }
  }
  async change(entry: AtlasEntry, to?: string) {
    const { space } = this;
    const selected = this.selected;
    const affected =
      selected && (selected.path === entry.path || selected.path.startsWith(`${entry.path}/`));
    if (this.doc && !(await this.doc.flush())) return;
    try {
      if (to) await api("atlas.move", { space, from: entry.path, to });
      else await api("atlas.delete", { space, path: entry.path });
      await this.refresh(space);
      if (affected) {
        const moved = this.entries.find(
          (e) => e.path === to + selected.path.slice(entry.path.length),
        );
        if (to && moved) await this.open(moved);
        else await this.go(this.section);
      }
    } catch (error) {
      this.fail(error);
    }
  }
}
