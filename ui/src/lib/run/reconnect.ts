import { RestartWindow } from "../../../../shared/restart-window";

export interface AgentExit {
  type: "agent.exit";
  restarting?: boolean;
  code: number | null;
  signal?: string;
  message?: string;
}

/**
 * Restarts a core that stopped: the shell starts a new process on the next command, so a
 * restart is a `hello` after a pause that grows with every failure in a row.
 */
export class Reconnect {
  readonly #window: RestartWindow;

  constructor(now?: () => number) {
    this.#window = new RestartWindow(undefined, now);
  }
  #pending = false;
  #held = false;
  #timer: ReturnType<typeof setTimeout> | undefined;

  /** True while a restart is on its way; the next status is the restarted core. */
  get pending(): boolean {
    return this.#pending;
  }

  /** True after the core said another window holds the project: no restart on a timer. */
  get held(): boolean {
    return this.#held;
  }

  /** Stops restarts until a core answers; the next command starts one by itself. */
  hold(): void {
    this.#held = true;
    this.#pending = false;
    clearTimeout(this.#timer);
  }

  /** Schedules a restart; returns false when every attempt is spent. */
  schedule(restart: () => void, planned = false): boolean {
    clearTimeout(this.#timer);
    // A confirmed service replacement already has a launcher. Wait for it, not the crash budget.
    const delay = planned ? 0 : this.#window.next();
    if (delay === undefined) {
      this.#pending = false;
      return false;
    }
    this.#pending = true;
    this.#timer = setTimeout(restart, delay);
    return true;
  }

  /** The core answered: returns whether this was a restart. */
  ready(): boolean {
    const restarted = this.#pending;
    this.#pending = false;
    this.#held = false;
    clearTimeout(this.#timer);
    this.#window.ready();
    return restarted;
  }

  dispose(): void {
    clearTimeout(this.#timer);
  }
}
