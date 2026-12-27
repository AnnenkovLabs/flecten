import { SvelteSet } from "svelte/reactivity";
import {
  type BrowserCommand,
  type BrowserDrawing,
  type BrowserEvent,
  type BrowserReply,
  BrowserReplySchema,
  type BrowserState,
  FILE_CHOICE_MAX_BYTES,
} from "../../../../shared/browser";
import type { BrowserProfile } from "../../../../shared/browser-library";
import { library } from "../browser-library/api";
import { encodeRecording as base64 } from "../composer/voice-recorder";
import { requestAgent, sendAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { readPreference } from "../preference-storage";
import { toast } from "../toast.svelte";
import { composeDrawing, type Drawing, hasDrawing, newDrawing } from "./draw";

const REVEALED_KEY = "flecten.browser.revealed";
/** Bytes of a chosen file in one command, which holds 4 MiB with the base64. */
const FILE_PIECE = 2 * 1024 * 1024;

export interface BrowserFrame {
  pageId: number;
  data: string;
}

/** What a chat's browser asks of the person while its pane is not looked at. */
export type TabMark = "waiting" | "active";

function readRevealed(): string[] {
  try {
    const value: unknown = JSON.parse(readPreference(REVEALED_KEY, "") ?? "[]");
    return Array.isArray(value) ? value.filter((id) => typeof id === "string") : [];
  } catch {
    return [];
  }
}

/**
 * The browsers of this window's chats, as the runtime reports them. Pictures stay outside
 * reactive state: they arrive up to thirty times a second and only the canvas reads them.
 */
export class BrowserStore {
  states = $state<Record<string, BrowserState>>({});
  /** The chat whose page gets the keyboard once the person has it. */
  focusWanted = $state<string | null>(null);
  /** The first offer to import logins still waits for a choice. */
  offerImport = $state(false);
  /** The still pictures of paused pages with what the person draws on them. */
  drawings = $state<Record<string, Drawing>>({});
  profiles = $state<BrowserProfile[]>([]);
  readonly #pausing = new Set<string>();
  readonly #watched = new Map<string, Extract<BrowserCommand, { action: "watch" }>>();
  readonly #held = new Map<string, ReturnType<typeof setInterval>>();
  /** Chats whose agent browser the person has already been shown. */
  readonly #revealed = new SvelteSet<string>(readRevealed());
  readonly #frames = new Map<string, BrowserFrame>();
  readonly #listeners = new Map<string, Set<(frame: BrowserFrame) => void>>();

  handle(event: BrowserEvent): void {
    if (event.kind === "state") {
      this.#apply(event.state);
      return;
    }
    const frame = { pageId: event.pageId, data: event.data };
    this.#frames.set(event.sessionId, frame);
    for (const listener of this.#listeners.get(event.sessionId) ?? []) listener(frame);
  }

  /** Calls the listener with the latest picture now and with every later one. */
  subscribe(sessionId: string, listener: (frame: BrowserFrame) => void): () => void {
    const set = this.#listeners.get(sessionId) ?? new Set();
    this.#listeners.set(sessionId, set.add(listener));
    const last = this.#frames.get(sessionId);
    if (last) listener(last);
    return () => {
      set.delete(listener);
      if (set.size === 0) this.#listeners.delete(sessionId);
    };
  }

  /** True once per chat, when the agent has a browser the person has not been shown. */
  needsReveal(sessionId: string): boolean {
    const state = this.states[sessionId];
    return (
      state?.openedBy === "agent" && state.status !== "closed" && !this.#revealed.has(sessionId)
    );
  }

  markRevealed(sessionId: string): void {
    if (!this.needsReveal(sessionId)) return;
    this.#revealed.add(sessionId);
    try {
      localStorage.setItem(REVEALED_KEY, JSON.stringify([...this.#revealed].slice(-200)));
    } catch {
      // Without storage the pane may open once more after a restart.
    }
  }

  mark(sessionId: string): TabMark | null {
    if (this.states[sessionId]?.handoff) return "waiting";
    return this.needsReveal(sessionId) ? "active" : null;
  }

  async command(command: BrowserCommand, timeoutMs = 30_000): Promise<BrowserReply> {
    const response = await requestAgent({ type: "browser", ...command }, timeoutMs);
    return BrowserReplySchema.parse(response.browser ?? {});
  }

  /** For input and watching, where an answer would only add traffic. */
  send(command: BrowserCommand): void {
    if (command.action === "watch") this.#watched.set(command.sessionId, command);
    sendAgent({ type: "browser", noReply: true, ...command });
  }

  /** One after another: a long paste must arrive in its order. */
  async type(sessionId: string, parts: string[]): Promise<void> {
    try {
      for (const text of parts)
        await this.command({ action: "input", sessionId, input: { kind: "text", text } });
    } catch (error) {
      this.#failed(error);
    }
  }

  /** Copies or cuts on the page and puts the text on this computer's clipboard. */
  async copy(sessionId: string, kind: "copy" | "cut"): Promise<void> {
    try {
      const { copied } = await this.command({ action: "input", sessionId, input: { kind } });
      if (copied) await navigator.clipboard.writeText(copied);
    } catch (error) {
      this.#failed(error);
    }
  }

  /** Sends what was chosen for a file field of the page; no files cancel the choice. */
  async choose(sessionId: string, id: string, files: readonly File[]): Promise<void> {
    // A slow link gets the time one piece needs.
    const send = (part: object) =>
      this.command({ action: "files", sessionId, id, ...part }, 90_000);
    try {
      if (files.reduce((sum, file) => sum + file.size, 0) >= FILE_CHOICE_MAX_BYTES) {
        toast.error(t("The chosen files are larger than 50 MB."));
        files = [];
      }
      for (const [index, file] of files.entries()) {
        const named = { file: index, name: file.name, mimeType: file.type };
        // An empty file has one piece too.
        for (let at = 0; at === 0 || at < file.size; at += FILE_PIECE) {
          const data = await base64(file.slice(at, at + FILE_PIECE));
          await send({ piece: { ...named, data } });
        }
      }
      await send({ end: files.length ? "send" : "cancel" });
    } catch (error) {
      this.#failed(error);
    }
  }

  /** A command the person started: its failure is shown to them. */
  async run(command: BrowserCommand): Promise<void> {
    try {
      // Opening may first download the browser.
      const reply = await this.command(command, 15 * 60_000);
      if (reply.state) this.#apply(reply.state);
    } catch (error) {
      this.#failed(error);
    }
  }

  #failed(error: unknown): void {
    toast.error(t("Browser: {0}", [error instanceof Error ? error.message : String(error)]));
  }

  /** The person takes control, on the page that asked for them. */
  async take(sessionId: string, pageId?: number): Promise<void> {
    this.focusWanted = sessionId;
    await this.run({ action: "control", sessionId, holder: "person" });
    // Tabs are the person's to switch only once control is theirs.
    const page = this.states[sessionId]?.pages.find((entry) => entry.id === pageId);
    if (page && !page.active)
      await this.run({ action: "tab", sessionId, operation: "select", id: page.id });
  }

  /** Stops the agent and gets the still picture to draw on. */
  async pause(sessionId: string): Promise<void> {
    if (this.#pausing.has(sessionId)) return;
    this.#pausing.add(sessionId);
    try {
      const reply = await this.command({ action: "pause", sessionId });
      if (reply.picture) {
        this.drawings[sessionId] = newDrawing(reply.picture);
        this.#hold(sessionId);
      }
      if (reply.state) this.#apply(reply.state);
    } catch (error) {
      this.#failed(error);
    } finally {
      this.#pausing.delete(sessionId);
    }
  }

  /**
   * Lets the agent go on, with the drawing if there is one. `keep` stores the picture before it
   * is sent off; what it returns sends it as the person's message when no call was waiting.
   * A failure keeps the drawing.
   */
  async resume(
    sessionId: string,
    keep?: (drawn: BrowserDrawing) => Promise<(marked: string) => void>,
  ): Promise<void> {
    const drawing = this.drawings[sessionId];
    if (drawing?.sending) return;
    if (drawing) drawing.sending = true;
    try {
      const width = this.states[sessionId]?.viewport.width ?? 0;
      const drawn =
        drawing && hasDrawing(drawing) ? await composeDrawing(drawing, width) : undefined;
      const say = drawn && (await keep?.(drawn));
      const reply = await this.command({
        action: "resume",
        sessionId,
        ...(drawn ? { drawing: drawn } : {}),
      });
      if (reply.marked !== undefined) say?.(reply.marked);
      if (reply.state) this.#apply(reply.state);
    } catch (error) {
      this.#failed(error);
    } finally {
      if (drawing) drawing.sending = false;
    }
  }

  async loadProfiles(): Promise<void> {
    try {
      this.profiles = (await library({ action: "profiles.list" })).profiles ?? [];
    } catch {
      // Without the list there is nothing to choose between.
    }
  }

  async sync(sessionId: string): Promise<void> {
    try {
      const reply = await this.command({ action: "state", sessionId });
      if (reply.state) this.#apply(reply.state);
      else if (reply.state === null) delete this.states[sessionId];
      this.offerImport = reply.offerImport ?? false;
    } catch {
      // The runtime is restarting; its next event brings the state.
    }
  }

  declineImport(): void {
    this.offerImport = false;
    this.send({ action: "logins.offered" });
  }

  reset(): void {
    for (const sessionId of [...this.#held.keys()]) this.#drop(sessionId);
    this.states = {};
    this.offerImport = false;
    this.#frames.clear();
  }

  #apply(state: BrowserState): void {
    const before = this.states[state.sessionId];
    if (before && state.saved && state.saved !== before.saved)
      toast.show(t("Saved: {0}", [state.saved]));
    this.states[state.sessionId] = state;
    if (state.status === "closed") this.#frames.delete(state.sessionId);
    if (state.control !== "paused") this.#drop(state.sessionId);
  }

  /** The runtime gives a paused page back when nobody watches, and a drawing may wait longer. */
  #hold(sessionId: string): void {
    clearInterval(this.#held.get(sessionId));
    const watch = () => {
      const last = this.#watched.get(sessionId);
      if (last) this.send(last);
    };
    this.#held.set(sessionId, setInterval(watch, 60_000));
  }

  #drop(sessionId: string): void {
    clearInterval(this.#held.get(sessionId));
    this.#held.delete(sessionId);
    delete this.drawings[sessionId];
  }
}
