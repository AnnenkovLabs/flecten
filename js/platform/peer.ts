export type Params = Record<string, unknown>;

interface Pending {
  resolve(value: unknown): void;
  reject(error: Error): void;
}

/** A request of the other side while its answer, or the stream it answered with, goes on. */
interface Served {
  controller: AbortController;
  iterator?: AsyncIterator<unknown>;
}

export interface Service {
  /** Answers a request; an async iterable is sent as a stream. */
  serve(method: string, params: Params, signal: AbortSignal, id: number): Promise<unknown>;
  notified(method: string, params: Params): void;
}

/** An error of the core. Thrown on, it reaches the core again as the error it was. */
export class HostError extends Error {
  constructor(
    message: string,
    readonly code: string | undefined,
    readonly ref: number | undefined,
  ) {
    super(message);
    this.name = code === "cancelled" ? "AbortError" : "HostError";
  }
}

/** Both ends of a pipe that carries one JSON-RPC 2.0 message on each line. */
export class Peer {
  #lastId = 0;
  readonly #pending = new Map<number, Pending>();
  readonly #served = new Map<number, Served>();
  /** Streams that were left early and still clean up. */
  readonly #closing = new Set<Promise<unknown>>();

  constructor(
    readonly write: (line: string) => void,
    readonly service: Service,
  ) {}

  nextId(): number {
    this.#lastId += 1;
    return this.#lastId;
  }

  notify(method: string, params: Params): void {
    this.write(JSON.stringify({ jsonrpc: "2.0", method, params }));
  }

  /** Asks the other side. `ended` is called once neither the answer nor its stream goes on. */
  async request(
    method: string,
    params: Params,
    signal?: AbortSignal,
    { id = this.nextId(), ended = () => {} } = {},
  ): Promise<unknown> {
    const cancel = () => this.notify("cancel", { id, reason: messageOf(signal?.reason) });
    signal?.addEventListener("abort", cancel, { once: true });
    const finish = () => {
      signal?.removeEventListener("abort", cancel);
      ended();
    };
    let streams = false;
    try {
      signal?.throwIfAborted();
      const result = (await this.#ask(id, method, params)) as Params;
      streams = result.stream === true;
      return streams ? this.#stream(id, finish) : result.value;
    } finally {
      if (!streams) finish();
    }
  }

  receive(line: string): void {
    const message = JSON.parse(line) as Params;
    const { id, method } = message;
    const params = (message.params ?? {}) as Params;
    if (typeof method !== "string") this.#answered(message);
    else if (typeof id === "number") void this.#serve(id, method, params);
    else if (method === "cancel") this.#cancel(params);
    else if (method === "stream.return") this.#leave(params.id as number);
    else this.service.notified(method, params);
  }

  /** Aborts what still goes on and waits for its streams to clean up. */
  async close(reason: Error): Promise<void> {
    for (const pending of this.#pending.values()) pending.reject(reason);
    this.#pending.clear();
    for (const [id, served] of [...this.#served]) {
      served.controller.abort(reason);
      this.#leave(id);
    }
    await Promise.allSettled(this.#closing);
  }

  #ask(id: number, method: string, params: Params): Promise<unknown> {
    return new Promise((resolve, reject) => {
      this.#pending.set(id, { resolve, reject });
      this.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    });
  }

  #answered(message: Params): void {
    const pending = this.#pending.get(message.id as number);
    if (!pending) return;
    this.#pending.delete(message.id as number);
    const error = message.error as Params | undefined;
    if (!error) {
      pending.resolve(message.result ?? {});
      return;
    }
    const data = (error.data ?? {}) as { code?: string; ref?: number };
    pending.reject(new HostError(String(error.message), data.code, data.ref));
  }

  #stream(id: number, finish: () => void): AsyncIterableIterator<unknown> {
    let open = true;
    const end = () => {
      if (!open) return false;
      open = false;
      finish();
      return true;
    };
    const leave = () => {
      if (end()) this.notify("stream.return", { id });
    };
    return {
      [Symbol.asyncIterator]() {
        return this;
      },
      next: async () => {
        if (!open) return { done: true, value: undefined };
        try {
          const item = (await this.#ask(this.nextId(), "stream.next", { id })) as Params;
          if (item.done !== true) return { done: false, value: item.value };
          end();
          return { done: true, value: undefined };
        } catch (error) {
          end();
          throw error;
        }
      },
      return: async (value?: unknown) => {
        leave();
        return { done: true, value };
      },
      throw: async (error?: unknown) => {
        leave();
        throw error;
      },
    };
  }

  async #serve(id: number, method: string, params: Params): Promise<void> {
    try {
      const result =
        method === "stream.next"
          ? await this.#advance(params.id as number)
          : await this.#start(id, method, params);
      this.write(JSON.stringify({ jsonrpc: "2.0", id, result }));
    } catch (error) {
      this.write(JSON.stringify({ jsonrpc: "2.0", id, error: failure(error) }));
    }
  }

  async #start(id: number, method: string, params: Params): Promise<Params> {
    const served: Served = { controller: new AbortController() };
    this.#served.set(id, served);
    try {
      const value = await this.service.serve(method, params, served.controller.signal, id);
      if (!isStream(value)) return { value };
      served.iterator = value[Symbol.asyncIterator]();
      return { stream: true };
    } finally {
      if (!served.iterator) this.#served.delete(id);
    }
  }

  async #advance(id: number): Promise<Params> {
    const iterator = this.#served.get(id)?.iterator;
    if (!iterator) return { done: true };
    try {
      const item = await iterator.next();
      if (!item.done) return { value: item.value };
      this.#served.delete(id);
      return { done: true };
    } catch (error) {
      this.#served.delete(id);
      throw error;
    }
  }

  #cancel(params: Params): void {
    const reason = new Error(String(params.reason || "Cancelled"));
    reason.name = "AbortError";
    this.#served.get(params.id as number)?.controller.abort(reason);
  }

  #leave(id: number): void {
    const iterator = this.#served.get(id)?.iterator;
    if (!iterator) return;
    this.#served.delete(id);
    const closing = Promise.resolve(iterator.return?.())
      .catch(() => undefined)
      .finally(() => this.#closing.delete(closing));
    this.#closing.add(closing);
  }
}

function isStream(value: unknown): value is AsyncIterable<unknown> {
  return typeof value === "object" && value !== null && Symbol.asyncIterator in value;
}

export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error ?? "");
}

function failure(error: unknown): Params {
  return {
    code: -32000,
    message: messageOf(error),
    ...(error instanceof HostError && error.ref !== undefined ? { data: { ref: error.ref } } : {}),
  };
}
