import type { SessionState } from "../../shared/session-state";
import type { Event } from "../core/types";
import { DurableEventLog } from "../store/events/envelope";
import { recordSessionEvent } from "../store/events/index";
import { sessionPaths } from "../store/paths";
import { redactSecrets } from "./provider-secrets";

const DEFAULT_MAX_OPEN_LOGS = 32;
const MAX_STATE_CACHE = 128;

function leafEvent(event: Event): Event {
  if (event.type === "worker.event" || event.type === "subagent.event") {
    return leafEvent(event.event);
  }
  return event;
}

function durableStateKey(event: Event): { key: string; fingerprint: string; skip: boolean } | null {
  let scope = "main";
  let state: SessionState | undefined;
  const sessionId = event.sessionId ?? "system";
  if (event.type === "session.state") {
    state = event.state;
  } else if (event.type === "worker.event" && event.event.type === "session.state") {
    scope = "worker";
    state = event.event.state;
  } else if (event.type === "subagent.event" && event.event.type === "session.state") {
    scope = `subagent:${event.id}`;
    state = event.event.state;
  } else {
    return null;
  }
  if (state.phase === "writing" && !state.stopRequested) {
    return { key: `${sessionId}:${scope}`, fingerprint: "", skip: true };
  }
  const fingerprint = JSON.stringify({
    phase: state.phase,
    running: state.running,
    stopRequested: state.stopRequested,
    interrupted: state.interrupted,
    queue: state.queue,
    approvals: state.approvals,
    approvalResolutions: state.approvalResolutions,
    questions: state.questions,
    questionResolutions: state.questionResolutions,
    jobs: state.jobs.map(({ durationMs: _d, ...job }) => job),
  });
  return { key: `${sessionId}:${scope}`, fingerprint, skip: false };
}

/**
 * Durable logs of every session: one append-only file per session plus the session index.
 * Secrets of the config are masked before anything reaches the disk.
 */
export class SessionLogs {
  readonly #cwd: string;
  readonly #secrets: () => readonly string[];
  readonly #maxOpenLogs: number;
  readonly #logs = new Map<string, Promise<DurableEventLog>>();
  readonly #closing = new Map<string, Promise<void>>();
  readonly #activeWrites = new Map<string, Set<Promise<void>>>();
  readonly #lastState = new Map<string, string>();
  #indexWrites: Promise<void> = Promise.resolve();
  #indexFailure: { error: unknown } | undefined;

  constructor(cwd: string, secrets: () => readonly string[], maxOpenLogs = DEFAULT_MAX_OPEN_LOGS) {
    this.#cwd = cwd;
    this.#secrets = secrets;
    this.#maxOpenLogs = Math.max(1, maxOpenLogs);
  }

  /** Number of currently cached open event log handles. */
  get openCount(): number {
    return this.#logs.size;
  }

  async persist(event: Event): Promise<void> {
    if (leafEvent(event).type === "tool.output") return;
    const stateCheck = durableStateKey(event);
    if (stateCheck) {
      if (stateCheck.skip) return;
      if (this.#lastState.get(stateCheck.key) === stateCheck.fingerprint) return;
      this.#lastState.delete(stateCheck.key);
      this.#lastState.set(stateCheck.key, stateCheck.fingerprint);
      if (this.#lastState.size > MAX_STATE_CACHE) {
        const oldest = this.#lastState.keys().next().value;
        if (oldest !== undefined) this.#lastState.delete(oldest);
      }
    }

    const failed = this.#indexFailure;
    if (failed) {
      this.#indexFailure = undefined;
      throw failed.error;
    }
    const sessionId = event.sessionId ?? "system";
    const { promise: written, resolve } = Promise.withResolvers<void>();
    const writes = this.#activeWrites.get(sessionId) ?? new Set();
    this.#activeWrites.set(sessionId, writes.add(written));
    try {
      const log = await this.#open(sessionId);
      const safe = JSON.parse(redactSecrets(JSON.stringify(event), this.#secrets())) as Event;
      await log.append(safe, { fsync: true });
      // The index is derived from the fsynced log: its rewrite follows the event instead of
      // holding the model request, keeps its order, and a failure surfaces on the next write.
      const indexed = recordSessionEvent(this.#cwd, safe).catch((error: unknown) => {
        this.#indexFailure ??= { error };
      });
      this.#indexWrites = Promise.all([this.#indexWrites, indexed]).then(() => undefined);
    } finally {
      writes.delete(written);
      if (writes.size === 0) this.#activeWrites.delete(sessionId);
      resolve();
      this.#evictOverflow(sessionId);
    }
  }

  /** Wait until the events already handed over for this session are in its log. */
  async written(sessionId: string): Promise<void> {
    await Promise.all(this.#activeWrites.get(sessionId) ?? []);
  }

  /** Wait for the derived sidebar index without closing a live session's log. */
  async indexed(): Promise<void> {
    await this.#indexWrites;
    if (this.#indexFailure) throw this.#indexFailure.error;
  }

  /** Closes the log of a session, before it is deleted, moved, or evicted. */
  async close(sessionId: string): Promise<void> {
    this.#clearStatePrefix(sessionId);
    const pending = this.#logs.get(sessionId);
    if (!pending) {
      await this.#closing.get(sessionId);
      return;
    }
    this.#logs.delete(sessionId);
    const closing = pending.then(
      (log) => log.close(),
      () => undefined,
    );
    const tracked = closing
      .catch(() => undefined)
      .finally(() => {
        if (this.#closing.get(sessionId) === tracked) this.#closing.delete(sessionId);
      });
    this.#closing.set(sessionId, tracked);
    await closing;
    await this.#indexWrites;
  }

  async closeAll(): Promise<void> {
    this.#lastState.clear();
    await Promise.all([
      ...[...this.#logs.keys()].map((sessionId) => this.close(sessionId)),
      ...this.#closing.values(),
    ]);
    await this.#indexWrites;
  }

  #clearStatePrefix(sessionId: string): void {
    const prefix = `${sessionId}:`;
    for (const key of this.#lastState.keys()) {
      if (key.startsWith(prefix)) this.#lastState.delete(key);
    }
  }

  #evictOverflow(keepSessionId: string): void {
    if (this.#logs.size <= this.#maxOpenLogs) return;
    for (const candidate of [...this.#logs.keys()]) {
      if (this.#logs.size <= this.#maxOpenLogs) break;
      if (candidate === keepSessionId || this.#activeWrites.has(candidate)) continue;
      void this.close(candidate).catch(() => undefined);
    }
  }

  async #open(sessionId: string): Promise<DurableEventLog> {
    const existing = this.#logs.get(sessionId);
    if (existing) {
      this.#logs.delete(sessionId);
      this.#logs.set(sessionId, existing);
      return existing;
    }
    const closing = this.#closing.get(sessionId);
    if (closing) await closing.catch(() => undefined);
    const again = this.#logs.get(sessionId);
    if (again) return again;
    const opened = DurableEventLog.open(sessionPaths(this.#cwd, sessionId).events, sessionId);
    opened.catch(() => {
      if (this.#logs.get(sessionId) === opened) this.#logs.delete(sessionId);
    });
    this.#logs.set(sessionId, opened);
    this.#evictOverflow(sessionId);
    return opened;
  }
}
