import interactionNotice from "../../prompts/summary-interaction-notice.md" with { type: "text" };
import type { SessionState } from "../../shared/session-state";
import type { SummaryInteraction } from "../../shared/summary-interaction";
import { createEventBus } from "../core/session/event-bus";
import type { SessionHandle, SessionOptions } from "../core/session/session";
import type { Command, Event, Message, RoutedCommand, SessionId } from "../core/types";
import { isWaiterCommand, type WaiterCommand } from "./conversation-helpers";
import { EventJournal, type JournalReplay, type StampedEvent } from "./event-journal";
import { SummaryInteractions } from "./summary-interactions";

export type StampedListener = (event: StampedEvent) => void;

export interface SessionPoolOptions {
  atlas?: import("../atlas/atlas").Atlas;
  /** Builds a handle for a session (restoring its queue) or for a new task. */
  create(sessionId: SessionId | undefined): Promise<SessionHandle>;
  /** How many tasks may run at the same time (sessions.maxConcurrent). */
  maxActive(): number;
  /** Refresh live catalogs before a run reads its tool and instruction snapshot. */
  beforeRun?(sessionId?: SessionId): Promise<void>;
  /** Called after an idle session handle is evicted so external resources (e.g. log FDs) can close. */
  onEvict?(sessionId: SessionId): void | Promise<void>;
  secrets?(): readonly string[];
}

export interface SessionActivity {
  sessionId: SessionId;
  running: boolean;
  turns: number;
  queue: number;
  approvals: number;
  jobs: number;
  state?: SessionState | undefined;
}

const MAX_IDLE_HANDLES = 8;

/** Thrown when sessions.maxConcurrent leaves no room for one more run. */
export class TaskLimitError extends Error {}

/**
 * One handle per session: each task has its own run, queue, approvals and terminals, so a
 * long task never blocks work in another one. Commands go to the session they name, or to
 * the focused one. Every event gets a sequence number for replay after a window reload.
 */
export class SessionPool implements SessionHandle {
  readonly #options: SessionPoolOptions;
  readonly #handles = new Map<SessionId, SessionHandle>();
  readonly #bus = createEventBus();
  readonly #stamped = new Set<StampedListener>();
  readonly #journal: EventJournal;
  readonly #used = new WeakMap<SessionHandle, number>();
  readonly #inFlight = new Map<SessionId, number>();
  readonly #editing = new Set<SessionId>();
  readonly #summaryInteractions: SummaryInteractions;
  #liveRuns = 0;
  #intervened: Set<SessionId> | undefined;
  #summaryWake: ReturnType<typeof setImmediate> | undefined;
  #fresh: Promise<SessionHandle> | undefined;
  #focused: SessionHandle | undefined;
  #creating: Promise<unknown> = Promise.resolve();

  constructor(options: SessionPoolOptions) {
    this.#options = options;
    this.#journal = new EventJournal(options.secrets);
    this.#summaryInteractions = new SummaryInteractions(
      () => this.#scheduleSummaryWake(),
      options.secrets ?? (() => []),
    );
  }

  /** Listeners get every event of every session, numbered for replay. */
  subscribeStamped(listener: StampedListener): () => void {
    this.#stamped.add(listener);
    return () => this.#stamped.delete(listener);
  }

  subscribe(listener: (event: Event) => void): () => void {
    return this.#bus.subscribe(listener);
  }

  replay(sessionId: SessionId): JournalReplay {
    return this.#journal.replay(sessionId);
  }

  activity(): SessionActivity[] {
    return [...this.#handles].map(([sessionId, handle]) => ({ sessionId, ...handle.peek() }));
  }

  send(command: RoutedCommand): Promise<unknown> {
    const target = command.sessionId ?? this.#focused?.getSessionId();
    return this.#withSession(target, () => this.#dispatch(command, target));
  }

  withHandle<T>(id: SessionId, operation: (handle: SessionHandle) => Promise<T>): Promise<T> {
    return this.#withSession(id, async () => {
      if (this.#editing.has(id)) throw new Error("Conversation history is changing");
      const handle = await this.#handleFor(id);
      if (this.#editing.has(id)) throw new Error("Conversation history is changing");
      return operation(handle);
    });
  }

  async #dispatch(command: RoutedCommand, target: SessionId | undefined): Promise<unknown> {
    if (target && this.#editing.has(target)) throw new Error("Conversation history is changing");
    if (target && (command.type === "run" || command.type === "stop"))
      this.#intervened?.add(target);
    if (
      this.#options.atlas &&
      (command.type === "run" || command.type === "queue.add") &&
      command.actor !== "twin" &&
      !command.attachmentSnapshot &&
      (command.type !== "run" || !command.internal)
    ) {
      const prompt = command.type === "run" ? command.prompt : command.text;
      const mentions = await this.#options.atlas.mentions(prompt, AbortSignal.timeout(30_000));
      if (mentions.length)
        command = {
          ...command,
          attachments: [...(command.attachments ?? []), ...mentions.map((file) => file.path)],
        };
    }
    if (command.type === "run") return this.#run(command);
    if (command.type === "stop" && target && !command.target)
      this.#summaryInteractions.cancelPending(target);
    if (command.sessionId === undefined && isWaiterCommand(command)) return this.#approve(command);
    const handle = await this.#route(command.sessionId);
    if (handle.getSessionId() && this.#editing.has(handle.getSessionId() as string))
      throw new Error("Conversation history is changing");
    const { sessionId: _sessionId, ...rest } = command;
    const result = await handle.send(rest as Command);
    if (command.type === "stop") await handle.flush();
    const sessionId = handle.getSessionId();
    if (sessionId) this.#handles.set(sessionId, handle);
    return result;
  }

  receiveSummaryInteraction(sessionId: string, summaryId: string, event: SummaryInteraction): void {
    if (this.#handles.has(sessionId) && !this.#editing.has(sessionId))
      this.#summaryInteractions.receive(sessionId, summaryId, event);
  }

  takeSummaryContext(sessionId: string) {
    return this.#summaryInteractions.take(sessionId, true);
  }

  #scheduleSummaryWake(): void {
    if (this.#summaryWake || this.#summaryInteractions.pending().length === 0) return;
    this.#summaryWake = setImmediate(() => {
      this.#summaryWake = undefined;
      let available =
        this.#options.maxActive() -
        [...this.#handles.values()].filter((handle) => handle.isBusy()).length;
      for (const id of this.#summaryInteractions.pending()) {
        if (available <= 0) break;
        const handle = this.#handles.get(id);
        if (!handle || this.#editing.has(id) || handle.isBusy()) continue;
        const context = this.#summaryInteractions.take(id, false);
        if (!context) continue;
        available--;
        void handle
          .send({
            type: "run",
            sessionId: id,
            prompt: interactionNotice.trim(),
            internal: true,
            summaryWake: true,
            contexts: [context],
          })
          .catch((error: unknown) =>
            this.publish({
              type: "error",
              sessionId: id,
              code: "summary_interaction_failed",
              message: String(error),
            }),
          );
      }
    });
    this.#summaryWake.unref?.();
  }

  /** Excludes sends while a history change closes both roles and starts its replacement run. */
  async withIdleHistory<T>(
    sessionId: SessionId,
    operation: (
      start: (command: Extract<Command, { type: "run" }>) => Promise<unknown>,
    ) => Promise<T>,
  ): Promise<T> {
    this.#intervened?.add(sessionId);
    if (this.#editing.has(sessionId)) throw new Error("Conversation history is changing");
    this.#editing.add(sessionId);
    try {
      const handle = await this.#handleFor(sessionId);
      const status = handle.peek();
      if (handle.isBusy() || status.queue > 0 || status.jobs > 0 || status.approvals > 0)
        throw new Error(
          "Finish or stop the current work and clear queued messages before editing history",
        );
      await handle.flush();
      await this.close(sessionId);
      return await operation((command) => this.#run(command, true));
    } finally {
      this.#editing.delete(sessionId);
    }
  }

  isBusy(): boolean {
    return (
      this.#liveRuns > 0 || this.#editing.size > 0 || this.#all().some((handle) => handle.isBusy())
    );
  }

  busy(sessionId: SessionId): boolean {
    return this.#handles.get(sessionId)?.isBusy() ?? false;
  }

  /** Whether an internal run would be refused: a run is in progress or messages are queued. */
  running(sessionId: SessionId): boolean {
    const handle = this.#handles.get(sessionId);
    return handle ? this.#refusesInternal(handle) : false;
  }

  #refusesInternal(handle: SessionHandle): boolean {
    return (handle.isRunning?.() ?? handle.isBusy()) || handle.peek().queue > 0;
  }

  waitsFor(approvalId: string): boolean {
    return this.#owner(approvalId) !== undefined;
  }

  getSessionId(): SessionId | undefined {
    return this.#focused?.getSessionId();
  }

  getHistory(): readonly Message[] {
    return this.#focused?.getHistory() ?? [];
  }

  peek() {
    return this.#focused?.peek() ?? { running: false, turns: 0, queue: 0, approvals: 0, jobs: 0 };
  }

  update(next: Partial<SessionOptions> | ((sessionId?: string) => Partial<SessionOptions>)): void {
    for (const handle of this.#all())
      handle.update(typeof next === "function" ? next(handle.getSessionId()) : next);
  }

  updateSession(sessionId: string, next: Partial<SessionOptions>): void {
    this.#handles.get(sessionId)?.update(next);
  }

  /** App-owned durable controls use the same journal and live event stream as core events. */
  publish(event: Event): void {
    for (const item of this.#journal.accept(event)) {
      this.#bus.emit(item);
      for (const listener of this.#stamped) {
        try {
          listener(item);
        } catch {}
      }
    }
  }

  async flush(sessionId?: SessionId): Promise<void> {
    const handle = sessionId ? this.#handles.get(sessionId) : undefined;
    await Promise.all(
      (sessionId ? (handle ? [handle] : []) : this.#all()).map((item) => item.flush()),
    );
  }

  /** Closes the handle of a deleted session; the caller makes sure it is not running. */
  async close(sessionId: SessionId): Promise<void> {
    this.#intervened?.add(sessionId);
    this.#summaryInteractions.clear(sessionId);
    const handle = this.#handles.get(sessionId);
    if (!handle) return;
    this.#handles.delete(sessionId);
    this.#journal.forget(sessionId);
    if (this.#focused === handle) this.#focused = undefined;
    await handle.dispose().catch(() => undefined);
  }

  async dispose(): Promise<void> {
    this.#intervened = undefined;
    clearImmediate(this.#summaryWake);
    this.#summaryInteractions.dispose();
    const handles = this.#all();
    await Promise.all(
      handles.map((handle) => handle.send({ type: "stop" }).catch(() => undefined)),
    );
    await Promise.all(handles.map((handle) => handle.dispose().catch(() => undefined)));
    this.#handles.clear();
  }

  /** A command the user sends during startup takes precedence over the crash snapshot. */
  beginRecovery() {
    const touched = new Set<SessionId>();
    this.#intervened = touched;
    return {
      current: (id: SessionId) =>
        this.#intervened === touched && !touched.has(id) && !this.busy(id),
      dispose: () => {
        if (this.#intervened === touched) this.#intervened = undefined;
      },
    };
  }

  /** Acknowledge a real start, not a scheduled promise. Never steal focus or enqueue a second task. */
  resume(id: string, prompt: string, allowed: () => boolean): Promise<boolean> {
    return this.#withSession(id, () => this.#resume(id, prompt, allowed));
  }

  async #resume(id: string, prompt: string, allowed: () => boolean): Promise<boolean> {
    if (!allowed()) return false;
    const handle = await this.#prepare(id, false);
    if (!allowed() || handle.isBusy()) return false;
    return new Promise<boolean>((resolve) => {
      const finish = (started: boolean) => {
        unsubscribe();
        resolve(started);
      };
      const unsubscribe = handle.subscribe((event) => {
        const leaf = event.type === "worker.event" ? event.event : event;
        if (leaf.type === "session.started") finish(leaf.resumed === true);
      });
      void handle.send({ type: "run", prompt, sessionId: id, resumed: true }).then(
        () => finish(false),
        () => finish(false),
      );
    });
  }

  async #run(command: Extract<Command, { type: "run" }>, editing = false): Promise<unknown> {
    this.#liveRuns += 1;
    try {
      const handle = await this.#prepare(command.sessionId, editing);
      // A run another agent wrote, or one from a side chat, never takes the focus of the window.
      if (!command.internal) {
        if (command.actor !== "agent" && !command.background) this.#focus(handle);
      } else if (this.#refusesInternal(handle)) throw new Error("The chat is busy.");
      return await handle.send(command);
    } finally {
      this.#liveRuns -= 1;
    }
  }

  async #prepare(requested: SessionId | undefined, editing: boolean): Promise<SessionHandle> {
    await this.#options.beforeRun?.(requested);
    if (!editing && requested && this.#editing.has(requested))
      throw new Error("Conversation history is changing");
    const existing = requested === undefined ? undefined : this.#handles.get(requested);
    if (!existing?.isBusy()) {
      const running = [...this.#handles.values()].filter((handle) => handle.isBusy()).length;
      if (running >= this.#options.maxActive()) {
        throw new TaskLimitError(
          `${running} tasks are already running (sessions.maxConcurrent limit). Wait for one to finish or stop it.`,
        );
      }
    }
    const handle = existing ?? (await this.#handleFor(requested));
    if (!editing && requested && this.#editing.has(requested))
      throw new Error("Conversation history is changing");
    return handle;
  }

  /** An approval or question answered without a session goes to the task waiting for it. */
  async #approve(command: WaiterCommand): Promise<unknown> {
    if (
      command.type === "approval.respond" ||
      command.type === "question.respond" ||
      command.type === "question.dismiss"
    ) {
      const owner = this.#owner(command.id) ?? (await this.#route(undefined));
      return owner.send(command);
    }
    const groups = new Map<SessionHandle, string[]>();
    for (const id of command.ids) {
      const owner = this.#owner(id) ?? (await this.#route(undefined));
      groups.set(owner, [...(groups.get(owner) ?? []), id]);
    }
    const results = await Promise.all(
      [...groups].map(([handle, ids]) => handle.send({ ...command, ids })),
    );
    return results.flat();
  }

  #owner(approvalId: string): SessionHandle | undefined {
    for (const handle of this.#handles.values()) {
      if (handle.waitsFor(approvalId)) return handle;
    }
    return undefined;
  }

  async #route(sessionId: SessionId | undefined): Promise<SessionHandle> {
    if (sessionId !== undefined) return this.#handleFor(sessionId);
    if (this.#focused) return this.#focused;
    const handle = await this.#freshHandle();
    this.#focus(handle);
    return handle;
  }

  /** The handle of a session; a session without one gets a new handle bound to it. */
  async #handleFor(sessionId: SessionId | undefined): Promise<SessionHandle> {
    if (sessionId === undefined) {
      const handle = await this.#freshHandle();
      this.#fresh = undefined;
      return handle;
    }
    const known = this.#handles.get(sessionId);
    if (known) return known;
    const creating = this.#creating.then(async () => {
      const again = this.#handles.get(sessionId);
      if (again) return again;
      const handle = await this.#build(sessionId);
      this.#handles.set(sessionId, handle);
      return handle;
    });
    this.#creating = creating.catch(() => undefined);
    return creating;
  }

  #freshHandle(): Promise<SessionHandle> {
    this.#fresh ??= this.#build(undefined);
    return this.#fresh;
  }

  async #build(sessionId: SessionId | undefined): Promise<SessionHandle> {
    const handle = await this.#options.create(sessionId);
    this.#used.set(handle, Date.now());
    handle.subscribe((event) => {
      if (event.type === "session.started" && !this.#handles.has(event.sessionId)) {
        this.#handles.set(event.sessionId, handle);
      }
      this.publish(event);
      if (
        event.type === "session.finished" ||
        event.type === "message.finished" ||
        (event.type === "worker.event" && event.event.type === "session.finished")
      )
        this.#scheduleSummaryWake();
    });
    return handle;
  }

  #focus(handle: SessionHandle): void {
    this.#focused = handle;
    this.#used.set(handle, Date.now());
  }

  #all(): SessionHandle[] {
    const handles = new Set(this.#handles.values());
    if (this.#focused) handles.add(this.#focused);
    return [...handles];
  }

  /** A handle can still look idle between creation and the first session.started event. */
  async #withSession<T>(id: SessionId | undefined, operation: () => Promise<T>): Promise<T> {
    if (id !== undefined) this.#inFlight.set(id, (this.#inFlight.get(id) ?? 0) + 1);
    try {
      return await operation();
    } finally {
      if (id !== undefined) {
        const remaining = (this.#inFlight.get(id) ?? 1) - 1;
        if (remaining > 0) this.#inFlight.set(id, remaining);
        else this.#inFlight.delete(id);
      }
      this.#evictIdle();
    }
  }

  #evictIdle(): void {
    if (this.#handles.size <= MAX_IDLE_HANDLES) return;
    const idle = [...this.#handles.entries()].filter(([sessionId, handle]) => {
      if (this.#inFlight.has(sessionId)) return false;
      if (handle === this.#focused || this.#editing.has(sessionId) || handle.isBusy()) return false;
      const status = handle.peek() as ReturnType<SessionHandle["peek"]> & { subagents?: number };
      return (
        !status.running &&
        status.queue === 0 &&
        status.approvals === 0 &&
        status.jobs === 0 &&
        (status.subagents ?? 0) === 0
      );
    });
    if (idle.length <= MAX_IDLE_HANDLES) return;
    idle.sort(([, left], [, right]) => (this.#used.get(left) ?? 0) - (this.#used.get(right) ?? 0));
    for (const [sessionId, handle] of idle.slice(0, idle.length - MAX_IDLE_HANDLES)) {
      this.#handles.delete(sessionId);
      this.#summaryInteractions.clear(sessionId);
      this.#journal.forget(sessionId);
      void handle
        .dispose()
        .catch(() => undefined)
        .finally(() => {
          void Promise.resolve(this.#options.onEvict?.(sessionId)).catch(() => undefined);
        });
    }
  }
}
