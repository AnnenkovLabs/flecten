import { emulatesScreen } from "./devtools/emulate";
import { VIEWPORT } from "./launch";
import type { SessionTab } from "./tab";

/** Pictures of the active tab, only while someone looks at the pane, in the pane's shape. */

const FRAME_MS = 1000 / 12;
const KEEP_MS = 30_000;
const QUALITY = 60;
/** How long the pane keeps a shape before the pages take it. */
const STILL_MS = 300;
const HEIGHT = { min: 600, max: 1600 };

export interface Watched {
  tabs(): SessionTab[];
  /** A step runs or the person draws: the page must not change under it. */
  busy(): boolean;
  resized(): void;
}

export class Watch {
  /** Size of every page that emulates no device; it stays when nobody watches. */
  size = { ...VIEWPORT };
  #height = VIEWPORT.height;
  #fitting: ReturnType<typeof setTimeout> | undefined;
  #tab: SessionTab | undefined;
  /** Width the pane asked for; 0 when nobody watches. */
  #width = 0;
  /** Size the running screencast has. */
  #size = "";
  #until: ReturnType<typeof setTimeout> | undefined;
  #next: ReturnType<typeof setTimeout> | undefined;
  #latest: Buffer | undefined;
  #sent = 0;
  #order: Promise<unknown> = Promise.resolve();

  constructor(
    private readonly active: () => SessionTab | undefined,
    private readonly frame: (pageId: number, data: string) => void,
    private readonly watched: Watched,
  ) {}

  /** Repeated by the pane; frames stop half a minute after the last call. */
  watch(width: number, height: number): Promise<void> {
    this.#width = Math.min(width, VIEWPORT.width);
    const shaped = Math.round((VIEWPORT.width * height) / width);
    const wanted = Math.min(HEIGHT.max, Math.max(HEIGHT.min, shaped));
    // A repeat of the same shape also catches a page that just stopped emulating.
    if (wanted !== this.#height || !this.#fitting) this.#fitSoon(wanted);
    clearTimeout(this.#until);
    this.#until = setTimeout(() => void this.stop(), KEEP_MS);
    this.#until.unref?.();
    return this.follow();
  }

  #fitSoon(height: number): void {
    this.#height = height;
    clearTimeout(this.#fitting);
    this.#fitting = setTimeout(() => void this.#fit(), STILL_MS);
    this.#fitting.unref?.();
  }

  async #fit(): Promise<void> {
    this.#fitting = undefined;
    if (this.watched.busy()) return this.#fitSoon(this.#height);
    this.size = { width: VIEWPORT.width, height: this.#height };
    const pages = this.watched
      .tabs()
      // A page with a dialog open does not answer, and an emulated screen is the agent's.
      .filter((tab) => !tab.dialog && !emulatesScreen(tab.page))
      .map((tab) => tab.page)
      .filter((page) => page.viewportSize()?.height !== this.size.height);
    if (!pages.length) return;
    await Promise.all(pages.map((page) => page.setViewportSize(this.size).catch(() => undefined)));
    await this.follow();
    this.watched.resized();
  }

  stop(): Promise<void> {
    clearTimeout(this.#until);
    clearTimeout(this.#fitting);
    this.#fitting = undefined;
    this.#width = 0;
    return this.follow();
  }

  /** Moves the screencast to the active tab, or ends it. */
  follow(): Promise<void> {
    // One change at a time: starting and stopping overlap badly.
    const next = this.#order.then(() => this.#apply());
    this.#order = next.catch(() => undefined);
    return next;
  }

  async #apply(): Promise<void> {
    const wanted = this.#width ? this.active() : undefined;
    const page = wanted?.page.viewportSize() ?? this.size;
    const size = {
      width: this.#width,
      height: Math.round((this.#width * page.height) / page.width),
    };
    const shape = `${size.width}x${size.height}`;
    const current = this.#tab;
    const resized = current && this.#size !== shape;
    if (current === wanted && !resized) return;
    this.#tab = undefined;
    clearTimeout(this.#next);
    this.#next = undefined;
    await current?.page.screencast.stop().catch(() => undefined);
    if (!wanted) return;
    this.#tab = wanted;
    this.#size = shape;
    await wanted.page.screencast.start({
      size,
      quality: QUALITY,
      onFrame: ({ data }) => this.#take(wanted.id, data),
    });
  }

  /** At most twelve a second; the newest one wins. */
  #take(pageId: number, data: Buffer): void {
    this.#latest = data;
    if (this.#next) return;
    this.#next = setTimeout(
      () => {
        this.#next = undefined;
        this.#sent = Date.now();
        if (this.#latest) this.frame(pageId, this.#latest.toString("base64"));
      },
      Math.max(0, this.#sent + FRAME_MS - Date.now()),
    );
  }
}
