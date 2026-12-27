import { open } from "node:fs/promises";
import { basename, extname, join } from "node:path";
import type { CDPSession, Dialog, Locator, Page, Request } from "playwright-core";
import type { BrowserMode } from "../../shared/browser";
import { pageFunction } from "./devtools/format";
import { faultsSince, type TabLogs, watchLogs } from "./devtools/logs";
import { type OutlineLine, outlineLines } from "./outline";
import type { BrowserTab } from "./types";

/** Takes a name that no file has: a site must not replace what is already in the folder. */
export async function freePath(folder: string, name: string): Promise<string> {
  const ending = extname(name);
  const stem = name.slice(0, name.length - ending.length);
  for (let count = 1; ; count++) {
    const path = join(folder, count === 1 ? name : `${stem} (${count})${ending}`);
    try {
      await (await open(path, "wx")).close();
      return path;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
    }
  }
}

/** Values of the password fields of one document, spaced as the snapshot spaces them. */
const PASSWORDS = pageFunction(`() => {
  const found = [];
  const walk = (root) => {
    for (const element of root.querySelectorAll("*")) {
      if (element.localName === "input" && element.type === "password" && element.value)
        found.push(element.value.split(" ").filter(Boolean).join(" "));
      if (element.shadowRoot) walk(element.shadowRoot);
    }
  };
  walk(document);
  return found;
}`);

export interface TabEvents {
  /** Address, title or loading changed. */
  changed(): void;
  navigated(tab: SessionTab): void;
  /** A page finished loading, or changed its address without loading. */
  visited(tab: SessionTab): void;
  /** Where a file the page offers is saved; the reply names it in the next result. */
  downloaded(tab: SessionTab, save: (folder: string) => Promise<string>): void;
  /** Whether nobody can answer a dialog later, so it is answered at once. */
  answersNow(): boolean;
  /** Field values that are never shown, because the person typed them. */
  typed: ReadonlySet<string>;
}

export class SessionTab implements BrowserTab {
  title = "";
  url = "";
  loading = false;
  /** Addresses this tab went through, for the back and forward buttons. */
  history: string[] = [];
  at = -1;
  /** Set by the caller of back or forward, read by the navigation it causes. */
  moving: "back" | "forward" | undefined;
  dialog: Dialog | undefined;
  /** The outline as the model last saw it, to tell what changed. */
  seen: OutlineLine[] = [];
  readonly #logs: TabLogs | undefined;
  readonly inflight = new Set<Request>();
  lastRequest = 0;
  #cdp: Promise<CDPSession> | undefined;
  readonly #typed: ReadonlySet<string>;
  #dialogWaiters = new Set<() => void>();

  constructor(
    readonly id: number,
    readonly page: Page,
    readonly mode: BrowserMode,
    events: TabEvents,
  ) {
    this.#typed = events.typed;
    this.#logs = mode === "devtools" ? watchLogs(page) : undefined;
    this.url = page.url();
    const main = () => page.mainFrame();
    page.on("request", (request) => {
      this.inflight.add(request);
      this.lastRequest = Date.now();
      if (request.isNavigationRequest() && request.frame() === main()) {
        this.loading = true;
        events.changed();
      }
    });
    const settled = (request: Request) => {
      this.inflight.delete(request);
      this.lastRequest = Date.now();
    };
    page.on("requestfinished", settled);
    page.on("requestfailed", (request) => {
      settled(request);
      if (request.isNavigationRequest() && request.frame() === main()) this.#loaded(events);
    });
    page.on("framenavigated", (frame) => {
      if (frame !== main()) return;
      this.#remember(frame.url());
      events.navigated(this);
      void this.#retitle(events).then(() => {
        if (!this.loading) events.visited(this);
      });
    });
    page.on("domcontentloaded", () => void this.#retitle(events));
    page.on("load", () => {
      this.#loaded(events);
      void this.#retitle(events).then(() => events.visited(this));
    });
    page.on("download", (download) =>
      events.downloaded(this, async (folder) => {
        const path = await freePath(folder, basename(download.suggestedFilename()) || "download");
        await download.saveAs(path);
        return path;
      }),
    );
    page.on("dialog", (dialog) => {
      // Leaving a page is what was asked for.
      if (dialog.type() === "beforeunload") void dialog.accept().catch(() => undefined);
      else if (events.answersNow())
        void (dialog.type() === "alert" ? dialog.accept() : dialog.dismiss()).catch(
          () => undefined,
        );
      else {
        this.dialog = dialog;
        for (const wake of this.#dialogWaiters) wake();
      }
    });
  }

  /** Present on devtools tabs only; `BrowserService.tab` hands out no other. */
  get console(): TabLogs["console"] {
    return this.#devtools().console;
  }

  get network(): TabLogs["network"] {
    return this.#devtools().network;
  }

  /** Errors and failed requests since then; empty outside devtools mode. */
  faultsSince(at: number): string {
    return this.#logs ? faultsSince(this.#logs, at) : "";
  }

  dispose(): void {
    this.#logs?.dispose();
  }

  #devtools(): TabLogs {
    if (!this.#logs) throw new Error("DevTools are only in devtools mode.");
    return this.#logs;
  }

  #loaded(events: TabEvents): void {
    this.loading = false;
    events.changed();
  }

  #remember(url: string): void {
    this.url = url;
    if (url === "about:blank" && this.at < 0) return;
    if (this.moving === "back") this.at = Math.max(0, this.at - 1);
    else if (this.moving === "forward") this.at = Math.min(this.history.length - 1, this.at + 1);
    else if (this.history[this.at] !== url) {
      this.history = [...this.history.slice(0, this.at + 1), url];
      this.at = this.history.length - 1;
    }
    this.moving = undefined;
  }

  async #retitle(events: TabEvents): Promise<void> {
    this.title = await this.page.title().catch(() => this.title);
    events.changed();
  }

  /** Resolves when a dialog opens: the action that opened it cannot finish before an answer. */
  dialogOpens(): { opened: Promise<void>; stop(): void } {
    let wake = () => {};
    const opened = new Promise<void>((resolve) => {
      wake = resolve;
      this.#dialogWaiters.add(wake);
    });
    return { opened, stop: () => this.#dialogWaiters.delete(wake) };
  }

  dialogText(): string {
    const dialog = this.dialog;
    return dialog
      ? `A dialog is open (${dialog.type()}): ${JSON.stringify(dialog.message())}.`
      : "";
  }

  locator(ref: string): Locator {
    return this.page.locator(`aria-ref=${ref}`);
  }

  cdp(): Promise<CDPSession> {
    if (this.mode !== "devtools") throw new Error("DevTools are only in devtools mode.");
    this.#cdp ??= this.page.context().newCDPSession(this.page);
    return this.#cdp;
  }

  /** A new snapshot: the refs in it are the ones `locator` resolves from now on. */
  async outline(boxes = false): Promise<OutlineLine[]> {
    const yaml = await this.page.ariaSnapshot({ mode: "ai", boxes, timeout: 10_000 });
    const secrets = new Set<string>();
    await Promise.all(
      this.page.frames().map(async (frame) => {
        const found = await frame.evaluate(PASSWORDS).catch(() => []);
        for (const value of found as string[]) secrets.add(value);
      }),
    );
    return outlineLines(yaml, secrets, this.#typed);
  }
}
