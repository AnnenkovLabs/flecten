import { randomUUID } from "node:crypto";
import type { BrowserHandoff, BrowserState } from "../../shared/browser";

/**
 * Who acts in one browser. The other side only watches: the person until they take control,
 * the agent's browser calls until it is given back.
 */

/** A window that stops watching for this long is gone, and control goes back. */
const LEASE_MS = 3 * 60_000;
export const HOLD_MS = 30 * 60_000;
const ALIVE_MS = 10_000;

/** How a wait ended. */
export type Released = "given" | "declined" | "timeout" | "closed";

export class Control {
  holder: BrowserState["control"];
  handoff: BrowserState["handoff"];
  /** When the person took control, and the address shown then. */
  since = Date.now();
  from = "";
  #held = 0;
  readonly #released = new Set<(how: Released) => void>();
  readonly #taken = new Set<() => void>();
  #lease: ReturnType<typeof setTimeout> | undefined;

  constructor(
    holder: BrowserState["control"],
    private readonly changed: () => void,
    /** The window stopped watching while the person had control; this ends in `leave`. */
    private readonly expired: () => void,
  ) {
    this.holder = holder;
    this.watched();
  }

  /** A browser call of the agent is on hold. */
  get agentWaits(): boolean {
    return this.#held > 0;
  }

  take(address: string): void {
    this.#stopAgent("person", address);
  }

  /** Nobody acts while the person draws on a still picture of the page. */
  pause(address: string): void {
    this.#stopAgent("paused", address);
  }

  #stopAgent(holder: "person" | "paused", address: string): void {
    if (this.holder === holder) return;
    if (this.holder === "agent") {
      this.since = Date.now();
      this.from = address;
    }
    this.holder = holder;
    this.watched();
    for (const listener of this.#taken) listener();
    this.changed();
  }

  /** Back to the agent; this is also what completes a request. */
  give(): void {
    if (this.holder !== "agent" || this.handoff) this.#end("given");
  }

  /** The window is gone. An open request stays open: going away is not doing it. */
  leave(): void {
    if (!this.handoff) {
      this.give();
      return;
    }
    clearTimeout(this.#lease);
    this.holder = "agent";
    this.changed();
  }

  /** The person cannot do what the handoff asks. */
  decline(id: string): void {
    if (this.handoff?.id === id) this.#end("declined");
  }

  close(): void {
    this.#end("closed");
  }

  #end(how: Released): void {
    clearTimeout(this.#lease);
    this.holder = "agent";
    this.handoff = undefined;
    for (const release of this.#released) release(how);
    this.changed();
  }

  /** Renewed while the window watches. */
  watched(): void {
    if (this.holder === "agent") return;
    clearTimeout(this.#lease);
    this.#lease = setTimeout(() => this.expired(), LEASE_MS);
    this.#lease.unref?.();
  }

  onTake(listener: () => void): () => void {
    this.#taken.add(listener);
    return () => this.#taken.delete(listener);
  }

  /** Holds a call until the agent's turn, at most half an hour. */
  async wait(signal: AbortSignal, alive: () => void): Promise<Released> {
    signal.throwIfAborted();
    const waiting = Promise.withResolvers<Released>();
    const release = (how: Released) => waiting.resolve(how);
    const stop = () => waiting.reject(signal.reason);
    const limit = setTimeout(() => release("timeout"), HOLD_MS);
    // A held call is not a stuck one.
    const beat = setInterval(alive, ALIVE_MS);
    this.#released.add(release);
    signal.addEventListener("abort", stop, { once: true });
    this.#held += 1;
    this.changed();
    try {
      return await waiting.promise;
    } finally {
      clearTimeout(limit);
      clearInterval(beat);
      this.#released.delete(release);
      signal.removeEventListener("abort", stop);
      this.#held -= 1;
      this.changed();
    }
  }

  /** Asks the person to take control and do something; giving it back completes the request. */
  async ask(
    request: Omit<BrowserHandoff, "id">,
    signal: AbortSignal,
    alive: () => void,
  ): Promise<Released> {
    const id = randomUUID();
    this.handoff = { id, ...request };
    try {
      return await this.wait(signal, alive);
    } finally {
      if (this.handoff?.id === id) this.handoff = undefined;
      this.changed();
    }
  }
}
