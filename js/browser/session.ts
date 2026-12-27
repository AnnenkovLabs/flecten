import { mkdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { BrowserContext, Page } from "playwright-core";
import type {
  BrowserDrawing,
  BrowserHandoff,
  BrowserInput,
  BrowserMode,
  BrowserState,
} from "../../shared/browser";
import { Control, type Released } from "./control";
import { pageFunction } from "./devtools/format";
import { FileChoice } from "./file-choice";
import { hostOf, hostOfUrl, isUnderAny } from "./hosts";
import { sendInput } from "./input";
import { type Engine, newContext } from "./launch";
import { describeMarks } from "./marks";
import { SaveOffers, watchSubmits } from "./offer-save";
import type { OutlineLine } from "./outline";
import { PasskeyRequests } from "./passkey-requests";
import { installPasskeys } from "./passkeys";
import { requestPicture } from "./request-picture";
import { SessionTab } from "./tab";
import type { StorageState, StoredCookie } from "./types";
import { isLocked, type SentLogin, type Vault } from "./vault";
import { Watch } from "./watch";

/** The browser of one chat: its context, tabs, logins and what the person sees of it. */

const ABSORB_MS = 5_000;
/** The core gives the whole closing 30 seconds. */
const STATE_MS = 10_000;

/** What is typed into the fields of one document, spaced as the snapshot spaces it. */
const FIELDS = pageFunction(`() => {
  const found = [];
  const walk = (root) => {
    for (const element of root.querySelectorAll("*")) {
      const typed = element.localName === "textarea" || element.localName === "input";
      const value = typed ? element.value : element.isContentEditable ? element.textContent : "";
      if (value) found.push(value.split(" ").filter(Boolean).join(" "));
      if (element.shadowRoot) walk(element.shadowRoot);
    }
  };
  walk(document);
  return found;
}`);

export interface SessionOptions {
  sessionId: string;
  mode: BrowserMode;
  openedBy: BrowserState["openedBy"];
  vault: Vault;
  /** Whether it was asked for with the person's extensions. */
  extensions: boolean;
  /** The sign-ins it uses; the main profile's name is empty. */
  profile: { id: string; name: string };
  /** A password or a username the person sent, to be kept out of what the model reads. */
  sent(login: SentLogin): void;
  visited(url: string, title: string, by: "agent" | "person"): void;
  publish(session: BrowserSession): void;
  frame(sessionId: string, pageId: number, data: string): void;
}

const NO_SESSIONS =
  "The saved logins are locked, so this browser starts without the saved sessions. The person can unlock them in the Flecten window.";

/** What the person drew while a call was on hold: it becomes part of that call's result. */
export interface Drawn {
  drawing: BrowserDrawing;
  /** What the marks are on. */
  marked: string;
}

const cookieKey = (cookie: StoredCookie) => `${cookie.domain} ${cookie.path} ${cookie.name}`;

export class BrowserSession {
  readonly tabs = new Map<number, SessionTab>();
  readonly watch: Watch;
  status: BrowserState["status"] = "starting";
  step: BrowserState["step"];
  install: BrowserState["install"];
  error: string | undefined;
  /** Lines for the agent's next result, such as a finished download. */
  notices: string[] = [];
  /** Where a file the page offers is saved. */
  folder: string;
  /** The last file the person downloaded, which only the window can tell them about. */
  #saved: string | undefined;
  /** Steps that last changed nothing, so a repeat can be named. */
  idle = new Set<string>();
  readonly control: Control;
  readonly choice = new FileChoice(() => this.publish());
  readonly offers: SaveOffers;
  readonly passkeys: PasskeyRequests;
  /** Whether the browser it runs in has the extensions. */
  #extensions: boolean;
  /** The elements of the still picture the person draws on. */
  #paused: OutlineLine[] = [];
  #drawn: Drawn | undefined;
  /** What the person typed while in control; the agent is never shown it. */
  readonly typed = new Set<string>();
  #fields: Promise<Set<string>> = Promise.resolve(new Set());
  #context: BrowserContext | undefined;
  #seeded: StorageState = { cookies: [], origins: [] };
  #active = 0;
  #next = 1;
  #absorbing: ReturnType<typeof setTimeout> | undefined;
  #closed = false;
  /** Main frame navigations of all tabs. */
  navigations = 0;

  constructor(readonly options: SessionOptions) {
    this.control = new Control(
      options.openedBy === "person" ? "person" : "agent",
      () => this.publish(),
      () => void this.#left(),
    );
    const { vault, profile } = options;
    this.offers = new SaveOffers(vault, () => this.publish(), profile.id);
    this.passkeys = new PasskeyRequests(vault, () => this.publish(), profile.id);
    this.#extensions = options.extensions;
    // As the core's own fallback, until a call of the agent names the chat's folder.
    this.folder = join(tmpdir(), "flecten-browser", options.sessionId);
    this.watch = new Watch(
      () => this.active(),
      (pageId, data) => options.frame(options.sessionId, pageId, data),
      {
        tabs: () => [...this.tabs.values()],
        busy: () => this.step !== undefined || this.control.holder === "paused",
        resized: () => this.publish(),
      },
    );
  }

  get mode(): BrowserMode {
    return this.options.mode;
  }

  /** Id of the profile it is signed in with. */
  get profile(): string {
    return this.options.profile.id;
  }

  async start(engine: Engine): Promise<void> {
    const state = await this.options.vault.signIns(this.profile).catch((error: unknown) => {
      if (!isLocked(error)) throw error;
      this.notices.push(NO_SESSIONS);
      return { cookies: [], origins: [] };
    });
    this.#extensions = engine.extensions;
    this.notices.push(...engine.problems);
    const { context, seeded } = await newContext(engine, state);
    if (this.#closed) {
      await context.close();
      throw new Error("The browser was closed.");
    }
    this.#context = context;
    this.#seeded = seeded;
    context.on("page", (page) => this.#adopt(page));
    context.on("close", () => this.#lost());
    await installPasskeys(context, this.passkeys.handlers);
    await watchSubmits(context, (frame, sent) => {
      if (this.control.holder !== "person") return;
      const url = frame.url();
      this.options.sent({ site: hostOfUrl(url) ?? "", ...sent });
      // A locked vault has nothing to compare with, so nothing is offered.
      void this.offers.submitted(url, sent).catch(() => undefined);
    });
    await this.newTab();
    this.status = "open";
    this.install = undefined;
    this.publish();
  }

  /** The browser process ended under us. */
  #lost(): void {
    if (this.#closed) return;
    clearTimeout(this.#absorbing);
    this.#context = undefined;
    this.tabs.clear();
    this.status = "failed";
    this.error = "The browser stopped.";
    this.publish();
  }

  #adopt(page: Page): SessionTab {
    const known = [...this.tabs.values()].find((tab) => tab.page === page);
    if (known) return known;
    const tab = new SessionTab(this.#next++, page, this.mode, {
      typed: this.typed,
      changed: () => this.publish(),
      navigated: () => {
        this.choice.end(page);
        this.navigations += 1;
        this.publish();
        this.idle.clear();
        this.#scheduleAbsorb();
      },
      downloaded: (_, save) => void this.#download(save),
      visited: ({ url, title }) =>
        this.options.visited(url, title, this.control.holder === "person" ? "person" : "agent"),
      // The person does not see native dialogs, so none may wait for them.
      answersNow: () => this.control.holder === "person",
    });
    this.tabs.set(tab.id, tab);
    this.#active = tab.id;
    if (page.viewportSize()?.height !== this.watch.size.height)
      void page.setViewportSize(this.watch.size).catch(() => undefined);
    // A crashed page answers nothing any more.
    page.on("crash", () => {
      this.notices.push(`Tab ${tab.id} crashed and was closed. Its address was ${tab.url}`);
      void page.close().catch(() => undefined);
    });
    page.on("close", () => {
      tab.dispose();
      this.tabs.delete(tab.id);
      if (this.#active === tab.id) this.#active = [...this.tabs.keys()].at(-1) ?? 0;
      this.#refresh();
    });
    const opener = this.tabs.size > 1;
    if (opener) this.notices.push(`A new tab opened and is active now (tab ${tab.id}).`);
    this.#refresh();
    return tab;
  }

  async #download(save: (folder: string) => Promise<string>): Promise<void> {
    try {
      await mkdir(this.folder, { recursive: true });
      const path = await save(this.folder);
      this.notices.push(`Downloaded: ${path}`);
      if (this.control.holder === "person") {
        this.#saved = path;
        this.publish();
      }
    } catch {
      this.notices.push("A download did not finish.");
    }
  }

  active(): SessionTab | undefined {
    return this.tabs.get(this.#active);
  }

  /** The active tab, making one when the last was closed. */
  async tab(): Promise<SessionTab> {
    return this.active() ?? (await this.newTab());
  }

  async newTab(): Promise<SessionTab> {
    if (!this.#context) throw new Error("The browser is not ready.");
    const page = await this.#context.newPage();
    const tab = this.#adopt(page);
    // Awaited, so that the first thing done in the tab sees the shape the others have.
    await page.setViewportSize(this.watch.size).catch(() => undefined);
    // A tab asked for is not news.
    this.notices = this.notices.filter((line) => !line.includes(`(tab ${tab.id})`));
    return tab;
  }

  #found(id: number): SessionTab {
    const tab = this.tabs.get(id);
    if (!tab) throw new Error(`There is no tab ${id}. browser_tabs with list shows them.`);
    return tab;
  }

  select(id: number): SessionTab {
    const tab = this.#found(id);
    this.#active = id;
    void tab.page.bringToFront().catch(() => undefined);
    this.#refresh();
    return tab;
  }

  async closeTab(id: number): Promise<void> {
    await this.#found(id).page.close();
  }

  #refresh(): void {
    void this.watch.follow();
    this.publish();
  }

  publish(): void {
    if (this.#closed) return;
    this.#listen();
    this.options.publish(this);
  }

  /** Only while the person drives: the agent has its own upload step. */
  #listen(): void {
    const driven = this.control.holder === "person" ? [...this.tabs.values()] : [];
    this.choice.follow(driven.map((tab) => tab.page));
  }

  state(): BrowserState {
    const tab = this.active();
    const { holder, agentWaits, handoff } = this.control;
    return {
      sessionId: this.options.sessionId,
      status: this.status,
      mode: this.mode,
      pages: [...this.tabs.values()].map((page) => ({
        id: page.id,
        title: page.title,
        url: page.url,
        loading: page.loading,
        active: page.id === this.#active,
      })),
      canGoBack: (tab?.at ?? 0) > 0,
      canGoForward: tab !== undefined && tab.at < tab.history.length - 1,
      viewport: tab?.page.viewportSize() ?? this.watch.size,
      openedBy: this.options.openedBy,
      control: holder,
      agentWaits,
      profile: this.options.profile.name,
      extensions: this.#extensions,
      ...(this.step ? { step: this.step } : {}),
      ...(this.choice.shown ? { chooser: this.choice.shown } : {}),
      ...(handoff ? { handoff } : {}),
      ...(holder === "person" && this.passkeys.shown ? { passkey: this.passkeys.shown } : {}),
      ...(this.offers.offer ? { offerSave: this.offers.offer } : {}),
      ...(this.install ? { install: this.install } : {}),
      ...(this.#saved ? { saved: this.#saved } : {}),
      ...(this.error ? { error: this.error } : {}),
    };
  }

  async #fieldValues(): Promise<Set<string>> {
    const frames = [...this.tabs.values()].flatMap((tab) => (tab.dialog ? [] : tab.page.frames()));
    const values = await Promise.all(frames.map((frame) => frame.evaluate(FIELDS).catch(() => [])));
    return new Set(values.flat() as string[]);
  }

  /** Stops the agent and gives the still picture the person draws on. */
  async pause(): Promise<string> {
    const tab = await this.tab();
    if (tab.dialog) throw new Error("A dialog is open on the page. Answer it first.");
    await this.#noteTyped();
    this.step = undefined;
    this.control.pause(tab.url);
    const picture = await tab.page.screenshot({
      type: "jpeg",
      quality: 90,
      scale: "css",
      timeout: 10_000,
    });
    this.#paused = await tab.outline(true).catch(() => []);
    return picture.toString("base64");
  }

  /** Lets the agent go on; gives the marked elements when no call waits to take them. */
  resume(drawing?: BrowserDrawing): string | undefined {
    if (this.control.holder !== "paused") return undefined;
    const elements = this.#paused;
    this.#paused = [];
    // Going on without a word finishes no request.
    if (!drawing || (!drawing.marks.length && !drawing.text.trim())) {
      this.control.leave();
      return undefined;
    }
    const marked = describeMarks(drawing.marks, elements);
    const waits = this.control.agentWaits;
    if (waits) this.#drawn = { drawing, marked };
    this.control.give();
    return waits ? undefined : marked;
  }

  takeDrawing(): Drawn | undefined {
    const drawn = this.#drawn;
    this.#drawn = undefined;
    return drawn;
  }

  takeControl(): void {
    if (this.control.holder === "person") return;
    this.step = undefined;
    this.#fields = this.#fieldValues();
    this.control.take(this.active()?.url ?? "");
  }

  async #noteTyped(): Promise<void> {
    if (this.control.holder !== "person") return;
    const before = await this.#fields;
    for (const value of await this.#fieldValues()) if (!before.has(value)) this.typed.add(value);
  }

  /** Notes what the person typed, then lets the agent go on. */
  async giveControl(): Promise<void> {
    await this.#noteTyped();
    this.control.give();
  }

  async #left(): Promise<void> {
    await this.#noteTyped();
    this.control.leave();
  }

  /** Asks the person to do something on the active page, with its picture for the card. */
  async ask(
    kind: BrowserHandoff["kind"],
    text: string,
    signal: AbortSignal,
    alive: () => void,
  ): Promise<{ site: string; released: Released }> {
    const tab = await this.tab();
    const site = (hostOfUrl(tab.page.url()) ?? "").slice(0, 253);
    const picture = tab.dialog ? undefined : await requestPicture(tab.page);
    const released = await this.control.ask(
      { kind, text, site, pageId: tab.id, ...(picture ? { picture } : {}) },
      signal,
      alive,
    );
    return { site, released };
  }

  /** The person's mouse and keyboard go straight to the page, while they have control. */
  async input(input: BrowserInput): Promise<string | undefined> {
    const tab = this.active();
    if (!tab || this.control.holder !== "person") return;
    // A dialog the agent left open must not freeze the page under the person.
    const stale = tab.dialog;
    tab.dialog = undefined;
    await stale?.dismiss().catch(() => undefined);
    return sendInput(tab.page, input);
  }

  #scheduleAbsorb(): void {
    clearTimeout(this.#absorbing);
    this.#absorbing = setTimeout(() => void this.#absorb().catch(() => undefined), ABSORB_MS);
    this.#absorbing.unref?.();
  }

  async #absorb(): Promise<void> {
    if (!this.#context) return;
    const context = this.#context;
    // A page whose script never ends does not tell its storage; the cookies need no page.
    const current = await Promise.race([
      context.storageState(),
      Bun.sleep(STATE_MS).then(async () => ({
        cookies: await context.cookies(),
        origins: this.#seeded.origins,
      })),
    ]);
    if (JSON.stringify(current) === JSON.stringify(this.#seeded)) return;
    await this.options.vault.keepSignIns(this.profile, this.#seeded, current);
    this.#seeded = current;
  }

  /** Adds logins that were imported while this browser was open. */
  async addCookies(cookies: StoredCookie[]): Promise<void> {
    if (!this.#context || !cookies.length) return;
    await this.#context.addCookies(cookies);
    const added = new Set(cookies.map(cookieKey));
    this.#seeded = {
      ...this.#seeded,
      cookies: [
        ...this.#seeded.cookies.filter((cookie) => !added.has(cookieKey(cookie))),
        ...cookies,
      ],
    };
  }

  /** The person removed these sites, so the open browser forgets them too. */
  async removeSites(sites: readonly string[]): Promise<void> {
    if (!this.#context) return;
    for (const { name, domain, path } of await this.#context.cookies()) {
      if (isUnderAny(hostOf(domain), sites))
        await this.#context.clearCookies({ name, domain, path });
    }
  }

  get closed(): boolean {
    return this.#closed;
  }

  /** `discard`: what it holds is not kept, because it was never signed in as its profile. */
  async close(discard = false): Promise<void> {
    if (this.#closed) return;
    clearTimeout(this.#absorbing);
    await this.watch.stop().catch(() => undefined);
    if (!discard) await this.#absorb().catch(() => undefined);
    this.#closed = true;
    await this.#context?.close().catch(() => undefined);
    this.tabs.clear();
    this.status = "closed";
    this.choice.follow([]);
    this.step = undefined;
    this.control.close();
    this.options.publish(this);
  }
}
