import type { AtlasSpace } from "./api";
import { AtlasStore, type Draft, type Intent, type View } from "./store.svelte";

export interface PaneTabs {
  /** Another page gets a tab of its own. */
  open(space: AtlasSpace, path: string): void;
  close(): void;
}

/** One page, board or canvas outside the Atlas screen: it never navigates away from it. */
export class AtlasPane extends AtlasStore {
  tabs!: PaneTabs;
  /** Set once the pane's own page was left for good, such as a deleted board. */
  #left = false;
  #disconnect: (() => void) | undefined;

  constructor(
    host: AtlasStore,
    public target: { space: AtlasSpace; path: string },
  ) {
    super(host.run, host.show, host);
    this.space = target.space;
  }

  /** The file this pane holds now: a retitle moves it. */
  get path(): string {
    return this.doc?.location.path || this.board || this.target.path;
  }

  async start(): Promise<void> {
    this.#disconnect = this.connect();
    const { space, path } = this.target;
    const find = () => this.entries(space).find((entry) => entry.path === path);
    if (!find()) await this.refresh(space);
    // A page that is gone is read anyway, so the core's own reason is what gets shown.
    await super.open(find() ?? { path, title: path, kind: "page" }, space);
  }

  stop(): void {
    this.#disconnect?.();
    this.doc?.dispose();
  }

  override open(
    entry: Parameters<AtlasStore["open"]>[0],
    space = this.space,
    intent?: Intent,
  ): Promise<void> {
    if (!this.#left && space === this.target.space && entry.path === this.path)
      return super.open(entry, space, intent);
    this.tabs.open(space, entry.path);
    return Promise.resolve();
  }

  /** A page that is not on disk yet is written first, then opened in its own tab. */
  override async draft(draft: Draft = {}): Promise<void> {
    const page = new AtlasStore(this.run, this.show, this.host);
    await page.draft({ space: this.space, ...draft });
    if ((await page.doc?.flush(true)) && page.doc)
      this.tabs.open(page.doc.location.space, page.doc.location.path);
    else this.fail(page.doc?.error || page.error);
    page.doc?.dispose();
  }

  override async go(view: Extract<View, "home" | "roadmap" | "memory" | "trash">): Promise<void> {
    if (!(await this.leave(view))) return;
    this.#left = true;
    this.tabs.close();
  }
}
