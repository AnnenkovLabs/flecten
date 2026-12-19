import type { StuckKind } from "../core/loop/stuck-detector";
import type { SessionEvent } from "../core/types";
import type { ToolContext } from "../tools/types";
import { localDateTime } from "../util/local-time";

type Incident = {
  incidentId: string;
  kind: "silent_pty" | "waiting_input" | "timeout" | "doom_loop" | "rate_limit";
  cause?: StuckKind;
  until?: number;
  attempt?: number;
};

/** Runtime-local capabilities expire on progress, replacement, stop or a new execution. */
export class WorkerWatchdog {
  readonly #alerts = new Map<string, Incident>();
  readonly #announced = new Set<Incident["kind"]>();
  readonly #terminals = new Map<string, () => void>();
  readonly #close = new Map<string, () => Promise<void>>();
  #active = false;

  constructor(
    private readonly notify: (message: string | undefined) => void,
    private readonly silenceMs = 30_000,
  ) {}

  start() {
    this.clear();
    this.#active = true;
  }

  clear() {
    this.#active = false;
    for (const remove of this.#terminals.values()) remove();
    this.#alerts.clear();
    this.#close.clear();
    this.#announced.clear();
    this.notify(undefined);
  }

  view() {
    return [...this.#alerts.values()];
  }

  #raise(key: string, details: Omit<Incident, "incidentId">, close?: () => Promise<void>) {
    if (!this.#active) return;
    const current = this.#alerts.get(key);
    const incidentId = current?.incidentId ?? crypto.randomUUID();
    const alert = { ...details, incidentId };
    this.#alerts.set(key, alert);
    if (close) this.#close.set(incidentId, close);
    if (this.#announced.has(alert.kind)) return;
    this.#announced.add(alert.kind);
    const detail = alert.cause ?? (alert.until ? `retry at ${localDateTime(alert.until)}` : "");
    this.notify(`Worker watchdog: ${alert.kind} ${detail}\nIncident ID: ${incidentId}`);
  }

  #resolve(key: string) {
    const old = this.#alerts.get(key);
    if (!old) return;
    this.#alerts.delete(key);
    this.#close.delete(old.incidentId);
    if (!this.#alerts.size) this.notify(undefined);
  }

  stuck = (cause: StuckKind | undefined) => {
    if (cause) this.#raise("loop", { kind: "doom_loop", cause });
    else this.#resolve("loop");
  };

  observe(event: SessionEvent) {
    if (event.type === "provider.retry" && event.kind === "rate_limit") {
      this.#raise("provider", { kind: "rate_limit", until: event.until, attempt: event.attempt });
    } else if (event.type === "error" && (event.limit === "rate" || event.status === 429)) {
      this.#raise("provider", {
        kind: "rate_limit",
        ...(event.resetAt ? { until: event.resetAt } : {}),
      });
    } else if (event.type === "message.finished") {
      this.#resolve("provider");
    } else if (event.type === "steer.applied") {
      this.#resolve("loop");
    }
  }

  /** Observe actual PTY activity after authorization, before output redaction and buffering. */
  watchTerminal: NonNullable<ToolContext["watchTerminal"]> = (session, close) => {
    if (!this.#active) return () => {};
    const key = `pty:${session.id}`;
    this.#terminals.get(key)?.();
    let timer: ReturnType<typeof setTimeout>;
    let waiting = false;
    const arm = () => {
      clearTimeout(timer);
      timer = setTimeout(() => this.#raise(key, { kind: "silent_pty" }, close), this.silenceMs);
      timer.unref?.();
    };
    const remove = () => {
      if (this.#terminals.get(key) !== remove) return;
      this.#terminals.delete(key);
      clearTimeout(timer);
      unsubscribe();
      this.#resolve(key);
    };
    const unsubscribe = session.onEvent((event) => {
      if (event.type === "exit" || event.type === "error") remove();
      else if (event.type === "data") {
        if (waiting) return remove();
        this.#resolve(key);
        arm();
      }
    });
    this.#terminals.set(key, remove);
    arm();
    return (state) => {
      if (this.#terminals.get(key) !== remove) return;
      if (state === "finished") return remove();
      clearTimeout(timer);
      waiting = true;
      this.#raise(key, { kind: state }, close);
    };
  };

  async kill(id: string) {
    const close = this.#close.get(id);
    if (!close) throw new Error("No stalled Worker terminal for this incident");
    for (const [key, incident] of this.#alerts) {
      if (incident.incidentId === id) this.#terminals.get(key)?.();
    }
    await close();
    return { stopped: true };
  }

  canRestart(id: string) {
    return (
      this.#alerts.get("loop")?.incidentId === id &&
      !this.#alerts.has("provider") &&
      !this.#terminals.size
    );
  }
}
