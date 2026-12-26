import { pathToFileURL } from "node:url";
import { z } from "zod";
import type {
  LoopEvent,
  ModulePlatformSetup,
  ServiceContract,
  ServiceFunction,
} from "../platform-sdk";
import { adapterOf, type Live } from "./adapters";
import { Call, Outbox } from "./call";
import { messageOf, type Params, Peer } from "./peer";
import { type AnyService, contracts, defineService, Registrations } from "./registry";

/** How long setups that still go on may take to clean up after the module was unloaded. */
const LATE_CLEANUP_MS = 5_000;

const OpenSchema = z.object({
  apiVersion: z.literal(1),
  module: z.string().min(1),
  entry: z.string().min(1),
  workspace: z.string().min(1),
  moduleRoot: z.string().min(1),
  sessionId: z.string().optional(),
});
type Open = z.infer<typeof OpenSchema>;

/** The services of one module, in a process that lives as long as they do. */
class PlatformHost {
  readonly #life = new AbortController();
  readonly #effects: Array<() => void | Promise<void>> = [];
  readonly #settingUp = new Set<Promise<unknown>>();
  readonly #peer: Peer;
  readonly #outbox: Outbox;
  #services = new Registrations("");
  #closed: Promise<void> | undefined;

  constructor(write: (line: string) => void) {
    this.#peer = new Peer(write, {
      serve: (method, params, signal, id) => this.#serve(method, params, signal, id),
      notified: (method, params) => this.#notified(method, params),
    });
    this.#outbox = new Outbox(this.#peer);
  }

  receive(line: string): void {
    this.#peer.receive(line);
  }

  /** Ends the module: running calls first, then its effects, last one first. */
  close(): Promise<void> {
    this.#closed ??= this.#cleanUp();
    return this.#closed;
  }

  /** Waits for effects whose setup had not ended when the module was unloaded. */
  async settled(): Promise<void> {
    await Promise.race([Promise.allSettled(this.#settingUp), Bun.sleep(LATE_CLEANUP_MS)]);
  }

  async #cleanUp(): Promise<void> {
    const owner = this.#services.owner;
    const reason = new Error(`Module ${owner} unloaded`);
    this.#life.abort(reason);
    await this.#peer.close(reason);
    const errors: unknown[] = [];
    for (const dispose of this.#effects.reverse()) {
      try {
        await dispose();
      } catch (error) {
        errors.push(error);
      }
    }
    if (errors.length) {
      const details = errors.map(messageOf).join("; ");
      throw new AggregateError(errors, `Module ${owner} cleanup failed: ${details}`);
    }
  }

  async #serve(method: string, params: Params, signal: AbortSignal, id: number): Promise<unknown> {
    if (method === "open") return this.#open(OpenSchema.parse(params));
    if (method === "call") return this.#call(params, new Call(id, signal, this.#outbox));
    if (method === "provider.stream") return this.#ownProvider(params, signal, id);
    if (method === "close") return this.close();
    throw new Error(`Unknown method ${method}`);
  }

  #notified(method: string, params: Params): void {
    const id = params.id as number;
    const callbacks = this.#outbox.callbacks.get(id);
    if (method === "emit") callbacks?.emit?.(params.event as LoopEvent);
    else if (method === "rateLimit")
      callbacks?.onRateLimit?.(params.attempt as number, params.delayMs as number);
    else if (method === "stop") Call.active.get(id)?.stop.abort();
    else if (method === "budget") {
      const call = Call.active.get(id);
      if (call) call.budget = params.text as string;
    }
  }

  async #open(open: Open): Promise<unknown> {
    const services = new Registrations(open.module);
    this.#services = services;
    const loaded = (await import(pathToFileURL(open.entry).href)) as { default?: unknown };
    if (typeof loaded.default !== "function")
      throw new Error("platform.entry must default-export a setup function");
    await (loaded.default as ModulePlatformSetup)({
      apiVersion: 1,
      workspace: open.workspace,
      moduleRoot: open.moduleRoot,
      sessionId: open.sessionId,
      signal: this.#life.signal,
      z,
      contracts,
      defineService,
      services: {
        provide: services.provide.bind(services),
        replace: services.replace.bind(services),
        wrap: services.wrap.bind(services),
        require: (contract) => this.#require(contract),
      },
      effect: (setup) => this.#effect(setup),
    });
    services.seal();
    return {
      registrations: services.offered.map(({ service, signature, mode }) => ({
        service,
        signature,
        mode,
      })),
      requirements: Object.fromEntries(services.requirements),
    };
  }

  #require<T extends ServiceFunction>(contract: ServiceContract<T>) {
    this.#services.requirements.set(contract.id, contract.signature);
    return (...args: Parameters<T>) =>
      this.#ask("require", contract, args, Call.current) as Promise<Awaited<ReturnType<T>>>;
  }

  #effect(setup: () => unknown): Promise<void> {
    const work = (async () => {
      this.#life.signal.throwIfAborted();
      const cleanup = (await setup()) as (() => void | Promise<void>) | undefined;
      if (!cleanup) return;
      if (this.#closed) await cleanup();
      else this.#effects.push(cleanup);
    })();
    this.#settingUp.add(work);
    const done = () => this.#settingUp.delete(work);
    work.then(done, done);
    return work;
  }

  async #call(params: Params, call: Call): Promise<unknown> {
    const registration = this.#services.offered[params.registration as number];
    if (!registration) throw new Error("Unknown service registration");
    const adapter = adapterOf(registration.service);
    const next: AnyService = (...changed) => this.#ask("next", registration, changed, call);
    let args: unknown[] = [];
    const value = await call.run(() => {
      args = adapter.open(call, params.input as never, (params.live ?? {}) as Live);
      return registration.apply(next)(...args);
    });
    return adapter.answer ? adapter.answer(args as never, value as never) : value;
  }

  /** Sends arguments to the step below or to a service of another module. */
  async #ask(
    method: "next" | "require",
    contract: { service?: string; id?: string; signature: string },
    args: unknown[],
    call: Call | undefined,
  ): Promise<unknown> {
    const service = contract.service ?? contract.id ?? "";
    const adapter = adapterOf(service);
    const { input, signal, stop, callbacks } = adapter.pack(args as never, call);
    const provider = callbacks?.provider;
    const params = {
      call: call?.id,
      input,
      emit: callbacks?.emit ? true : undefined,
      provider: provider ? { id: provider.id, model: provider.model } : undefined,
      ...(method === "require" ? { service, signature: contract.signature } : {}),
    };
    const value = await this.#outbox.ask(method, params, signal, callbacks, stop);
    return adapter.received ? adapter.received(args as never, value as never) : value;
  }

  /** The core runs its own step with a provider that a wrapper put in the place of its own. */
  async #ownProvider(params: Params, signal: AbortSignal, id: number): Promise<unknown> {
    const provider = this.#outbox.callbacks.get(params.id as number)?.provider;
    if (!provider) throw new Error("The provider is gone");
    return provider.stream(params.request as never, signal, (attempt, delayMs) =>
      this.#peer.notify("rateLimit", { id, attempt, delayMs }),
    );
  }
}

/** Serves the module that the first message names, until the core closes it or the pipe ends. */
export async function runPlatformHost(): Promise<void> {
  const write = process.stdout.write.bind(process.stdout);
  // Standard output carries the protocol, so what a module prints goes to standard error.
  process.stdout.write = process.stderr.write.bind(process.stderr) as typeof process.stdout.write;
  console.log = console.info = console.debug = console.error;
  process.on("unhandledRejection", (error) => {
    process.stderr.write(`${messageOf(error)}\n`);
  });
  const host = new PlatformHost((line) => {
    write(`${line}\n`);
  });
  for await (const line of lines(Bun.stdin.stream())) host.receive(line);
  await host.close().catch((error: unknown) => {
    process.stderr.write(`${messageOf(error)}\n`);
  });
  await host.settled();
  process.exit(0);
}

/** Lines end with a line feed only; other separators may stand inside JSON strings. */
export async function* lines(source: AsyncIterable<Uint8Array>): AsyncIterable<string> {
  const decoder = new TextDecoder();
  let parts: string[] = [];
  for await (const chunk of source) {
    let text = decoder.decode(chunk, { stream: true });
    for (let end = text.indexOf("\n"); end >= 0; end = text.indexOf("\n")) {
      yield parts.join("") + text.slice(0, end);
      parts = [];
      text = text.slice(end + 1);
    }
    if (text) parts.push(text);
  }
}
