import { AsyncLocalStorage } from "node:async_hooks";
import type { LoopEvent, ModelProvider } from "../platform-sdk";
import type { Params, Peer } from "./peer";

/** What the core may call back while one of our requests goes on. */
export interface Callbacks {
  emit?: ((event: LoopEvent) => void) | undefined;
  provider?: ModelProvider | undefined;
  onRateLimit?: ((attempt: number, delayMs: number) => void) | undefined;
}

const running = new AsyncLocalStorage<Call>();

/** Requests of modules, with the callbacks each of them left for the core. */
export class Outbox {
  readonly callbacks = new Map<number, Callbacks>();

  constructor(readonly peer: Peer) {}

  ask(
    method: string,
    params: Params,
    signal?: AbortSignal,
    callbacks?: Callbacks,
    stop?: AbortSignal,
  ): Promise<unknown> {
    const id = this.peer.nextId();
    if (callbacks) this.callbacks.set(id, callbacks);
    const stopped = () => this.peer.notify("stop", { id });
    const answer = this.peer.request(method, params, signal, {
      id,
      ended: () => {
        this.callbacks.delete(id);
        stop?.removeEventListener("abort", stopped);
      },
    });
    if (stop?.aborted) stopped();
    else stop?.addEventListener("abort", stopped, { once: true });
    return answer;
  }
}

/** One call of the core to a service of the module, until its answer or its stream ends. */
export class Call {
  /** Calls that go on, by the id of the request of the core. */
  static readonly active = new Map<number, Call>();
  readonly stop = new AbortController();
  budget: string | undefined;
  /** What the module got, to tell apart what it hands on unchanged. */
  given: { input?: unknown; emit?: unknown; provider?: unknown } = {};

  constructor(
    readonly id: number,
    readonly signal: AbortSignal,
    readonly outbox: Outbox,
  ) {
    Call.active.set(id, this);
  }

  /** The call that module code runs in now. */
  static get current(): Call | undefined {
    const call = running.getStore();
    return call && Call.active.has(call.id) ? call : undefined;
  }

  ask(
    method: string,
    params: Params,
    signal?: AbortSignal,
    callbacks?: Callbacks,
    stop?: AbortSignal,
  ): Promise<unknown> {
    return this.outbox.ask(method, params, signal, callbacks, stop);
  }

  tell(method: string, params: Params): void {
    this.outbox.peer.notify(method, { id: this.id, ...params });
  }

  /** Runs module code inside this call, also for each step of a stream it answers with. */
  async run(code: () => unknown): Promise<unknown> {
    let streams = false;
    try {
      const value = await running.run(this, async () => code());
      if (typeof value !== "object" || value === null || !(Symbol.asyncIterator in value))
        return value;
      streams = true;
      return this.#within((value as AsyncIterable<unknown>)[Symbol.asyncIterator]());
    } finally {
      if (!streams) Call.active.delete(this.id);
    }
  }

  #within(source: AsyncIterator<unknown>): AsyncIterableIterator<unknown> {
    return {
      [Symbol.asyncIterator]() {
        return this;
      },
      next: async () => {
        try {
          const item = await running.run(this, () => source.next());
          if (item.done) Call.active.delete(this.id);
          return item;
        } catch (error) {
          Call.active.delete(this.id);
          throw error;
        }
      },
      return: async () => {
        try {
          return (
            (await running.run(this, () => source.return?.())) ?? { done: true, value: undefined }
          );
        } finally {
          Call.active.delete(this.id);
        }
      },
    };
  }
}
