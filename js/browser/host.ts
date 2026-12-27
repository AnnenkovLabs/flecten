import type { BrowserMode, BrowserState } from "../../shared/browser";
import { lines } from "../platform/host";
import { messageOf, type Params, Peer } from "../platform/peer";
import { type CallArgs, type CallName, changes, header, navigate, runCall } from "./calls";
import { Core } from "./core";
import { type DevtoolsArgs, type DevtoolsName, devtoolsCall } from "./devtools-calls";
import { Engines, type Lease } from "./engines";
import type { Loadable } from "./live-chrome";
import { type PageCommand, paneCommand } from "./pane";
import { BrowserSession } from "./session";
import type { StoredCookie } from "./types";

/**
 * The browsers of all chats, one for each, in a process of their own. The core says what to do
 * and has the logins; `docs/RUST-JS-HOST.md` has the messages.
 */

const NO_BROWSER = "No browser is open. Call browser_open.";
const CLOSED = "The browser was closed.";
/** How long the browsers may take to close once the core is gone. */
const END_MS = 5_000;
/** The window redraws the bar of a download at most this often. */
const PROGRESS_MS = 250;

export interface OpenParams {
  sessionId: string;
  mode: BrowserMode;
  openedBy: BrowserState["openedBy"];
  extensions: boolean;
  /** The name of the main one is empty. */
  profile: { id: string; name: string };
}

interface Chat {
  session: BrowserSession;
  lease?: Lease;
}

const stopped = (signal: AbortSignal) =>
  new Promise<never>((_, reject) => {
    signal.addEventListener("abort", () => reject(signal.reason), { once: true });
  });

const firstLine = (error: unknown) => messageOf(error).split("\n")[0] ?? "";

export class BrowserHost {
  readonly peer: Peer;
  readonly #core: Core;
  readonly #engines: Engines;
  readonly #chats = new Map<string, Chat>();
  #closed: Promise<void> | undefined;

  constructor(write: (line: string) => void) {
    this.peer = new Peer(write, {
      serve: (method, params, signal, id) => this.#serve(method, params, signal, id),
      notified: (method, params) => this.#notified(method, params),
    });
    this.#core = new Core(this.peer);
    this.#engines = new Engines(this.#core);
  }

  session(sessionId: string): BrowserSession | undefined {
    return this.#chats.get(sessionId)?.session;
  }

  /** Closes every browser; what they are signed in with goes to the core first. */
  close(): Promise<void> {
    this.#closed ??= (async () => {
      await Promise.all([...this.#chats.keys()].map((id) => this.#close(id)));
      await this.#engines.dispose();
    })();
    return this.#closed;
  }

  /** The core is gone, so nothing can be kept any more. */
  async end(): Promise<void> {
    await this.#core.end(new Error("The core is gone."));
    await Promise.race([this.close(), Bun.sleep(END_MS)]);
  }

  #open(sessionId: unknown): BrowserSession {
    const session = this.session(sessionId as string);
    if (session?.status !== "open") throw new Error(NO_BROWSER);
    return session;
  }

  async #serve(method: string, params: Params, signal: AbortSignal, id: number): Promise<unknown> {
    const { sessionId } = params as { sessionId: string };
    switch (method) {
      case "browser.open":
        return this.#start(params as unknown as OpenParams, signal);
      case "browser.arrive":
        return this.#arrive(this.#open(sessionId), params.url as string | undefined, signal);
      case "browser.close":
        return this.#close(sessionId, params.discard === true);
      case "browser.call":
        return this.#call(this.#open(sessionId), params, signal, id);
      case "browser.devtools": {
        const session = this.#open(sessionId);
        if (session.mode !== "devtools")
          throw new Error('This needs devtools mode. Call browser_open with mode "devtools".');
        const folder = params.folder as string;
        const args = params.args as DevtoolsArgs[DevtoolsName];
        const tab = await session.tab();
        const work = devtoolsCall(tab, params.tool as DevtoolsName, args, { signal, folder });
        // A script behind an open dialog ends only with the dialog.
        return Promise.race([work, stopped(signal)]);
      }
      case "browser.hold":
        return this.#hold(sessionId, signal, () => this.#alive(id));
      case "browser.report":
        return this.#report(sessionId, params.from as string, params.changes === true);
      case "browser.drawing":
        return this.session(sessionId)?.takeDrawing() ?? null;
      case "browser.pane": {
        const session = this.session(sessionId);
        return session ? paneCommand(session, params.command as PageCommand) : {};
      }
      case "browser.cookies":
        return this.session(sessionId)?.addCookies(params.cookies as StoredCookie[]);
      case "browser.forget": {
        const sites = params.sites as string[];
        const sessions = [...this.#chats.values()].map((chat) => chat.session);
        await Promise.all(sessions.map((session) => session.removeSites(sites)));
        return;
      }
      case "extension.set":
        return this.#engines.live.set(
          params.id as string,
          params.extension as Loadable | undefined,
        );
      case "extension.runtimeId":
        return this.#engines.live.runtimeId(params.id as string) ?? null;
      case "close":
        return this.close();
      default:
        throw new Error(`Unknown method ${method}`);
    }
  }

  #notified(method: string, params: Params): void {
    if (method === "engine.progress") this.#core.installing(params);
    else if (method === "engine.retire") this.#engines.retire();
    else if (method === "browser.step") {
      const session = this.session(params.sessionId as string);
      if (!session) return;
      session.step = (params.step as BrowserState["step"]) ?? undefined;
      session.publish();
    } else if (method === "browser.notice")
      this.session(params.sessionId as string)?.notices.push(params.text as string);
    else if (method === "browser.profile")
      for (const { session } of this.#chats.values()) {
        if (session.profile !== params.id) continue;
        session.options.profile.name = params.name as string;
        session.publish();
      }
  }

  /** Shows that a request waiting for the person is not stuck. */
  #alive(id: number): void {
    this.#core.notify("alive", { id });
  }

  async #start(params: OpenParams, signal: AbortSignal): Promise<{ notes: string[] }> {
    const { sessionId, mode, extensions } = params;
    const session = new BrowserSession({
      ...params,
      vault: this.#core,
      sent: (login) => this.#core.notify("logins.sent", { sessionId, ...login }),
      visited: (url, title, by) =>
        this.#core.notify("browser.visited", { sessionId, url, title, by }),
      publish: () =>
        this.#core.notify("browser.state", {
          state: session.state(),
          navigations: session.navigations,
        }),
      frame: (_, pageId, data) => this.#core.notify("browser.frame", { sessionId, pageId, data }),
    });
    const chat: Chat = { session };
    this.#chats.set(sessionId, chat);
    session.publish();
    const notes: string[] = [];
    try {
      if (mode === "devtools") await this.#engine(chat, "chrome", extensions, signal);
      else
        await this.#engine(chat, "camoufox", extensions, signal).catch(async (error: unknown) => {
          signal.throwIfAborted();
          if (session.closed) throw error;
          notes.push(
            `Camoufox could not be started (${firstLine(error)}), so this browser is Chrome.`,
          );
          await this.#engine(chat, "chrome", extensions, signal);
        });
    } catch (error) {
      session.status = "failed";
      session.install = undefined;
      session.error = firstLine(error);
      session.publish();
      throw error;
    }
    return { notes };
  }

  async #engine(
    chat: Chat,
    kind: "chrome" | "camoufox",
    extensions: boolean,
    signal: AbortSignal,
  ): Promise<void> {
    const { session } = chat;
    let published = 0;
    const lease = await this.#engines.acquire(
      kind,
      extensions,
      (install) => {
        session.status = "installing";
        session.install = install;
        if (Date.now() - published < PROGRESS_MS && install.received < install.total) return;
        published = Date.now();
        session.publish();
      },
      signal,
      // Not the mode that was asked for: browse mode can fall back to Chrome.
      session.mode === "devtools",
    );
    try {
      if (session.closed) throw new Error(CLOSED);
      session.status = "starting";
      session.install = undefined;
      await session.start(lease.engine);
      if (session.closed) throw new Error(CLOSED);
      chat.lease = lease;
    } catch (error) {
      lease.release();
      throw error;
    }
  }

  async #arrive(session: BrowserSession, url: string | undefined, signal: AbortSignal) {
    const tab = await session.tab();
    const moved = url ? await navigate(tab, { url }, signal) : {};
    const { navigations } = session;
    return { url: tab.page.url(), ...moved, navigations, notices: session.notices.splice(0) };
  }

  async #close(sessionId: string, discard = false): Promise<void> {
    const chat = this.#chats.get(sessionId);
    if (!chat) return;
    this.#chats.delete(sessionId);
    await chat.session.close(discard);
    chat.lease?.release();
  }

  async #call(session: BrowserSession, params: Params, signal: AbortSignal, id: number) {
    session.folder = params.folder as string;
    const context = {
      session,
      tab: await session.tab(),
      vault: this.#core,
      call: id,
      signal,
      alive: () => this.#alive(id),
    };
    const args = params.args as CallArgs[CallName];
    const reply = await runCall(context, params.name as CallName, args);
    const images = reply.images?.map(({ bytes, mimeType }) => ({
      mimeType,
      data: Buffer.from(bytes).toString("base64"),
    }));
    const notes = [...reply.notes, ...session.notices.splice(0)];
    return { ...reply, notes, ...(images ? { images } : {}) };
  }

  /** Waits while the person has control; says since when if it had to. */
  async #hold(sessionId: string, signal: AbortSignal, alive: () => void) {
    let held: { since: number; from: string; timedOut: boolean } | null = null;
    for (;;) {
      const control = this.session(sessionId)?.control;
      if (!control || control.holder === "agent") return held;
      held ??= { since: control.since, from: control.from, timedOut: false };
      if ((await control.wait(signal, alive)) === "timeout") return { ...held, timedOut: true };
    }
  }

  /** The page after the person had it; nothing when the browser was closed. */
  async #report(sessionId: string, from: string, withChanges: boolean) {
    const session = this.session(sessionId);
    const tab = session?.status === "open" ? session.active() : undefined;
    if (!session || !tab) return null;
    const url = tab.page.url();
    const moved = from && from !== url;
    let page = moved ? `Address before: ${from}\nAddress now: ${url}` : header(tab);
    if (withChanges) {
      tab.title = await tab.page.title().catch(() => tab.title);
      const changed = await changes({ session, tab }, tab.seen, { url, title: tab.title });
      page = `${page}\n\n${changed.text}`;
    }
    return { url, page };
  }
}

/** Serves the browsers of one core until it closes the pipe or dies. */
export async function runBrowserHost(): Promise<void> {
  const write = process.stdout.write.bind(process.stdout);
  // Standard output carries the protocol.
  process.stdout.write = process.stderr.write.bind(process.stderr) as typeof process.stdout.write;
  console.log = console.info = console.debug = console.error;
  process.on("unhandledRejection", (error) => {
    process.stderr.write(`${firstLine(error)}\n`);
  });
  const host = new BrowserHost((line) => {
    write(`${line}\n`);
  });
  const end = () => void host.end().finally(() => process.exit(0));
  process.on("SIGTERM", end);
  for await (const line of lines(Bun.stdin.stream())) host.peer.receive(line);
  end();
}
