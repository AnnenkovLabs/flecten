import { join } from "node:path";
import type { BrowserEvent, BrowserMode, BrowserState } from "../../shared/browser";
import { type BrowserProfile, MAIN_PROFILE } from "../../shared/browser-library";
import type { ToolResult } from "../core/types";
import { type CallArgs, type CallName, type CallReply, navigate, runCall } from "./calls";
import type { TabLogs } from "./devtools/logs";
import { Engines } from "./engines";
import { type Extensions, openExtensions } from "./extensions";
import { Guard, type GuardedCall } from "./guard";
import { type History, openHistory } from "./history";
import type { Engine } from "./launch";
import { type Library, VaultLockedError } from "./logins";
import { openPrivateData, type PrivateData } from "./private-data";
import { BrowserSession, type SessionOptions } from "./session";
import type { SessionTab } from "./tab";

/**
 * The browsers of one runtime: one per chat, sharing the saved logins. Every tool goes through
 * `call`, so that a browser on another computer can take its place later.
 */

const IDLE_SESSION_MS = 60 * 60_000;
/** Opening a browser again after an unlock. */
const MOVE_MS = 2 * 60_000;
const NO_BROWSER = "No browser is open. Call browser_open.";

export interface BrowserServiceOptions {
  vault: Library;
  /** The browser folder: downloaded browsers, extensions and history. */
  installDir: string;
  emit(event: BrowserEvent): void;
  /** The folder whose last used profile a browser opens with. */
  project?: string;
}

export interface ServiceCallArgs extends CallArgs {
  open: {
    mode: BrowserMode;
    url?: string | undefined;
    extensions?: boolean | undefined;
    /** Name of a profile; `main` is the main one. */
    profile?: string | undefined;
  };
  close: Record<string, never>;
}
export type ServiceCallName = keyof ServiceCallArgs;

export interface CallOptions {
  /** Where files the page offers are saved. */
  folder?: string;
  /** Shows that a call waiting for the person is not stuck. */
  alive?(): void;
  /** Asks the person before a saved login is used; throws when they refuse. */
  approve?(login: { site: string; username: string }): Promise<void>;
}

interface Chat {
  session: BrowserSession;
  engine?: { kind: Engine["kind"]; extensions: boolean };
  idle?: ReturnType<typeof setTimeout>;
}

export class BrowserService {
  readonly vault: Library;
  readonly extensions: Extensions;
  readonly history: History;
  /** What the model sees in place of the person's values, and the way back. */
  readonly privacy: PrivateData;
  /** Logins the person let a chat use, as `chat login`. */
  readonly #approved = new Set<string>();
  #pruned = false;
  readonly #chats = new Map<string, Chat>();
  readonly #engines: Engines;
  readonly #opening = new Map<string, Promise<unknown>>();
  readonly #guard: Guard;
  /** Passwords that went into a page of a chat, to be kept out of its results. */
  readonly #secrets = new Map<string, Set<string>>();
  readonly #guided = new Set<string>();

  constructor(private readonly options: BrowserServiceOptions) {
    this.vault = options.vault;
    this.privacy = openPrivateData(this.vault);
    this.extensions = openExtensions(options.installDir);
    // Reading the setting throws while the vault is locked: nothing is recorded or dropped then.
    this.history = openHistory(
      options.installDir,
      async () => (await this.vault.privacy.get()).historyDays,
    );
    this.#engines = new Engines(options.installDir, this.extensions);
    this.#guard = new Guard({
      session: (id) => this.session(id),
      secrets: (id) => this.#secretsOf(id),
      privacy: this.privacy,
    });
  }

  #secret(sessionId: string, site: string, value: string, kind?: "password" | "code"): void {
    this.#secretsOf(sessionId).add(value);
    this.privacy.usedSecret(site, value, kind);
  }

  #secretsOf(sessionId: string): Set<string> {
    const found = this.#secrets.get(sessionId) ?? new Set<string>();
    this.#secrets.set(sessionId, found);
    return found;
  }

  /** Runs a browser tool: in turn, on hold while the person has control, without passwords. */
  guarded(call: GuardedCall, work: () => Promise<ToolResult>): Promise<ToolResult> {
    return this.#guard.run(call, work);
  }

  session(sessionId: string): BrowserSession | undefined {
    const chat = this.#chats.get(sessionId);
    if (chat) this.#touch(sessionId, chat);
    return chat?.session;
  }

  sessions(): BrowserSession[] {
    return [...this.#chats.values()].map((chat) => chat.session);
  }

  #touch(sessionId: string, chat: Chat): void {
    clearTimeout(chat.idle);
    chat.idle = setTimeout(() => void this.closeSession(sessionId), IDLE_SESSION_MS);
    chat.idle.unref?.();
  }

  #publish = (session: BrowserSession): void => {
    this.options.emit({ kind: "state", state: session.state() });
  };

  /** Starts the chat's browser, or switches its mode and carries the address over. */
  async open(
    sessionId: string,
    mode: BrowserMode,
    url: string | undefined,
    openedBy: BrowserState["openedBy"],
    signal: AbortSignal,
    extensions = true,
    /** Profile id or name; absent keeps the chat's, or takes the project's last. */
    profile?: string,
  ): Promise<CallReply> {
    const previous = this.#opening.get(sessionId);
    const next = (previous ?? Promise.resolve())
      .catch(() => undefined)
      .then(() => this.#open(sessionId, mode, url, openedBy, signal, extensions, profile));
    this.#opening.set(sessionId, next);
    try {
      return await next;
    } finally {
      if (this.#opening.get(sessionId) === next) this.#opening.delete(sessionId);
    }
  }

  async #open(
    sessionId: string,
    mode: BrowserMode,
    url: string | undefined,
    openedBy: BrowserState["openedBy"],
    signal: AbortSignal,
    extensions: boolean,
    asked: string | undefined,
  ): Promise<CallReply> {
    const current = this.session(sessionId);
    const notes: string[] = [];
    let target = url;
    let session = current;
    // A browser that opened locked has no profile of its own yet.
    const own = current?.locked ? current.locked.wanted : current?.profile;
    const { profile, all, waiting } = await this.#profile(asked, own);
    const name = profile.name || MAIN_PROFILE;
    if (current && current.profile !== profile.id)
      notes.push(
        `The browser was opened again with the sign-ins of the profile ${name}; the other pages were closed.`,
      );
    if (all.length > 1) {
      const others = all.filter((other) => other.id !== profile.id);
      const listed = others.map((other) => other.name || MAIN_PROFILE).join(", ");
      notes.push(`Profile: ${name}. Others: ${listed}.`);
    }
    const same =
      session?.mode === mode &&
      session.options.extensions === extensions &&
      session.profile === profile.id;
    const started = !same || session?.status !== "open";
    if (!session || started) {
      const carried = current?.active()?.url;
      target ??= carried?.startsWith("http") ? carried : undefined;
      await this.closeSession(sessionId);
      const wanted = { mode, extensions, openedBy, profile };
      session = await this.#start(sessionId, wanted, signal, notes);
    }
    const tab = await session.tab();
    const moved = target ? await navigate(tab, { url: target }, signal) : {};
    if (moved.note) notes.push(moved.note);
    const navigations = started ? session.navigations : (session.locked?.navigations ?? -1);
    session.locked = waiting && { ...waiting, navigations };
    return {
      ok: true,
      text: "",
      url: tab.page.url(),
      notes: [...notes, ...session.notices.splice(0)],
      ...(moved.error ? { error: moved.error } : {}),
    };
  }

  /** The one asked for, by id or name, else the chat's own, else the project's last, else main. */
  async #profile(
    asked: string | undefined,
    own: string | undefined,
  ): Promise<{
    profile: { id: string; name: string };
    all: BrowserProfile[];
    /** The logins are locked, so it cannot be told yet which profile is meant. */
    waiting?: { wanted: string | undefined };
  }> {
    const { project } = this.options;
    try {
      const all = await this.vault.profiles.list();
      const last = () => (project ? this.vault.profileFor(project) : MAIN_PROFILE);
      const wanted = asked ?? own ?? (await last());
      const named = wanted.trim().toLowerCase();
      const found = all.find(
        ({ id, name }) => id === wanted || (name || MAIN_PROFILE).toLowerCase() === named,
      );
      if (!found) {
        const listed = all.map((other) => other.name || MAIN_PROFILE).join(", ");
        throw new Error(`There is no profile ${wanted}. Profiles: ${listed}.`);
      }
      if (asked && project) await this.vault.rememberProfile(project, found.id);
      return { profile: { id: found.id, name: found.name }, all };
    } catch (error) {
      // Locked: the browser starts without any saved sign-ins, as the session says.
      if (!(error instanceof VaultLockedError)) throw error;
      const main = { id: MAIN_PROFILE, name: "" };
      return { profile: main, all: [], waiting: { wanted: asked ?? own } };
    }
  }

  async #start(
    sessionId: string,
    wanted: Pick<SessionOptions, "mode" | "extensions" | "openedBy" | "profile">,
    signal: AbortSignal,
    notes: string[],
  ): Promise<BrowserSession> {
    const { mode, extensions } = wanted;
    const session = new BrowserSession({
      sessionId,
      ...wanted,
      vault: this.vault,
      neverSave: join(this.options.installDir, "never-save"),
      sent: (site, username, password) => {
        if (username) this.privacy.usedLogin(site, username);
        if (password) this.#secret(sessionId, site, password);
      },
      visited: (url, title, by) =>
        void this.history.add({ url, title, by, sessionId }).catch(() => undefined),
      publish: this.#publish,
      frame: (id, pageId, data) =>
        this.options.emit({ kind: "frame", sessionId: id, pageId, data }),
    });
    // Not at startup: reading the setting may open the system keychain.
    if (!this.#pruned) {
      this.#pruned = true;
      void this.history.prune().catch(() => undefined);
    }
    const chat: Chat = { session };
    this.#chats.set(sessionId, chat);
    this.#touch(sessionId, chat);
    session.publish();
    let published = 0;
    const acquire = async (kind: Engine["kind"]) => {
      const engine = await this.#engines.acquire(
        kind,
        extensions,
        (install) => {
          session.status = "installing";
          session.install = install;
          if (Date.now() - published < 250 && install.received < install.total) return;
          published = Date.now();
          session.publish();
        },
        signal,
      );
      chat.engine = { kind, extensions };
      session.status = "starting";
      session.install = undefined;
      await session.start(engine);
    };
    try {
      if (mode === "devtools") await acquire("chrome");
      else
        await acquire("camoufox").catch(async (error: unknown) => {
          signal.throwIfAborted();
          const reason = (error instanceof Error ? error.message : String(error)).split("\n")[0];
          notes.push(`Camoufox could not be started (${reason}), so this browser is Chrome.`);
          this.#release(chat);
          await acquire("chrome");
        });
    } catch (error) {
      this.#release(chat);
      session.status = "failed";
      session.install = undefined;
      session.error = (error instanceof Error ? error.message : String(error)).split("\n")[0];
      session.publish();
      throw error;
    }
    return session;
  }

  #release(chat: Chat): void {
    if (chat.engine) this.#engines.release(chat.engine.kind, chat.engine.extensions);
    delete chat.engine;
  }

  /** True once per chat and mode: the guide of a mode is not repeated. */
  firstOpen(sessionId: string, mode: BrowserMode): boolean {
    const key = `${mode} ${sessionId}`;
    const first = !this.#guided.has(key);
    this.#guided.add(key);
    return first;
  }

  /** The one entry through which every tool works. */
  async call<Name extends ServiceCallName>(
    sessionId: string,
    name: Name,
    args: ServiceCallArgs[Name],
    signal: AbortSignal,
    { folder, alive, approve }: CallOptions = {},
  ): Promise<CallReply> {
    signal.throwIfAborted();
    if (name === "open") {
      const { mode, url, extensions, profile } = args as ServiceCallArgs["open"];
      const reply = await this.open(sessionId, mode, url, "agent", signal, extensions, profile);
      const session = this.session(sessionId);
      if (session && folder) session.folder = folder;
      return reply;
    }
    if (name === "close") {
      const open = this.session(sessionId) !== undefined;
      await this.closeSession(sessionId);
      const notes = [open ? "The browser is closed." : "No browser was open."];
      return { ok: true, text: "", url: "about:blank", notes };
    }
    const session = this.session(sessionId);
    if (session?.status !== "open")
      return { ok: false, text: "", url: "about:blank", notes: [], error: NO_BROWSER };
    if (folder) session.folder = folder;
    const tab = await session.tab();
    const reply = await runCall(
      {
        session,
        tab,
        vault: this.vault,
        signal,
        alive: () => alive?.(),
        secret: (site, value, kind) => this.#secret(sessionId, site, value, kind),
        named: (site, username) => this.privacy.usedLogin(site, username),
        approve: async ({ id, site, username }) => {
          if (this.#approved.has(`${sessionId} ${id}`)) return;
          if (!approve) throw new Error("This login needs the person's approval.");
          await approve({ site, username });
          this.#approved.add(`${sessionId} ${id}`);
        },
      },
      name as CallName,
      args as CallArgs[CallName],
    );
    reply.notes.push(...session.notices.splice(0));
    return reply;
  }

  /** After an unlock: browsers that opened without the saved sessions get them. */
  async restoreLogins(): Promise<void> {
    await Promise.all(this.sessions().map((session) => this.#unlocked(session)));
  }

  async #unlocked(session: BrowserSession): Promise<void> {
    const waiting = session.locked;
    session.locked = undefined;
    if (waiting) {
      const meant = await this.#profile(waiting.wanted, undefined).catch((error: Error) => {
        session.notices.push(error.message);
        return undefined;
      });
      if (meant && meant.profile.id !== session.profile) {
        const name = meant.profile.name || MAIN_PROFILE;
        const used =
          session.step !== undefined ||
          session.control.handoff !== undefined ||
          session.control.holder === "paused" ||
          session.navigations !== waiting.navigations;
        if (!used) return this.#reopen(session, meant.profile.id, name);
        session.notices.push(
          `The saved logins are unlocked, but this browser was used since it opened, so it stays on the main profile. browser_open with profile "${name}" changes that.`,
        );
      }
    }
    const { cookies } = await this.vault.storageState(session.profile);
    await session.addCookies(cookies);
  }

  async #reopen(session: BrowserSession, profile: string, name: string): Promise<void> {
    const { sessionId, openedBy, extensions } = session.options;
    const at = session.active()?.url;
    const url = at?.startsWith("http") ? at : undefined;
    session.discard();
    const signal = AbortSignal.timeout(MOVE_MS);
    await this.open(sessionId, session.mode, url, openedBy, signal, extensions, profile);
    this.session(sessionId)?.notices.push(
      `The saved logins were unlocked: this browser was opened again with the sign-ins of the profile ${name}.`,
    );
  }

  /** The active tab of a devtools browser, with its console and network history. */
  async tab(sessionId: string): Promise<SessionTab & TabLogs> {
    const session = this.session(sessionId);
    if (session?.status !== "open") throw new Error(NO_BROWSER);
    if (session.mode !== "devtools")
      throw new Error('This needs devtools mode. Call browser_open with mode "devtools".');
    return session.tab();
  }

  async closeSession(sessionId: string): Promise<void> {
    const chat = this.#chats.get(sessionId);
    if (!chat) return;
    this.#chats.delete(sessionId);
    clearTimeout(chat.idle);
    await chat.session.close();
    this.#release(chat);
  }

  async dispose(): Promise<void> {
    await Promise.all([...this.#chats.keys()].map((id) => this.closeSession(id)));
    await this.#engines.dispose();
  }
}
