import type { Core, EngineParts, InstallProgress } from "./core";
import { type Engine, launchEngine } from "./launch";
import { LiveChrome } from "./live-chrome";

/**
 * One browser process of each kind, and one of each without extensions, started on first use
 * and stopped when nobody needs it. The Chrome of devtools mode is one of its own: it trusts
 * localhost, which browse mode must not.
 */

type OnProgress = (progress: InstallProgress) => void;

/** A share of a running browser. */
export interface Lease {
  engine: Engine;
  /** Gives the share back, once. */
  release(): void;
}

const IDLE_MS = 5 * 60_000;
const INSTALL_MS = 30 * 60_000;

interface Entry {
  engine: Promise<Engine>;
  users: number;
  stop?: ReturnType<typeof setTimeout>;
  /** Started before a change of add-ons: stops as soon as nobody uses it. */
  stale?: boolean;
}

const keyOf = (kind: Engine["kind"], extensions: boolean, loopback = false) =>
  `${kind}${extensions ? "" : " clean"}${loopback ? " loopback" : ""}`;

export class Engines {
  readonly #running = new Map<string, Entry>();
  readonly #disposed = new AbortController();

  /** The Chromes that run with extensions. */
  readonly live = new LiveChrome();

  constructor(private readonly core: Pick<Core, "engine" | "notify">) {}

  /** The add-ons changed: Camoufox ends as soon as nobody uses it, and the next one gets them. */
  retire(): void {
    const key = keyOf("camoufox", true);
    const entry = this.#running.get(key);
    if (!entry) return;
    entry.stale = true;
    if (entry.users === 0) this.#stop(key, entry);
  }

  #stop(key: string, entry: Entry): void {
    clearTimeout(entry.stop);
    this.#running.delete(key);
    void entry.engine.then((engine) => engine.browser.close()).catch(() => undefined);
  }

  async acquire(
    kind: Engine["kind"],
    extensions: boolean,
    onProgress: OnProgress,
    signal: AbortSignal,
    loopback = false,
  ): Promise<Lease> {
    const key = keyOf(kind, extensions, loopback);
    const entry = this.#running.get(key) ?? this.#start(kind, extensions, loopback, onProgress);
    clearTimeout(entry.stop);
    entry.users += 1;
    let held = true;
    const release = () => {
      if (held) this.#release(key, entry);
      held = false;
    };
    const cancelled = Promise.withResolvers<never>();
    const cancel = () => cancelled.reject(signal.reason);
    signal.addEventListener("abort", cancel, { once: true });
    try {
      signal.throwIfAborted();
      // A cancelled call leaves the download running for the next one.
      return { engine: await Promise.race([entry.engine, cancelled.promise]), release };
    } catch (error) {
      release();
      throw error;
    } finally {
      signal.removeEventListener("abort", cancel);
    }
  }

  #release(key: string, entry: Entry): void {
    entry.users -= 1;
    // One that ended by itself is not in the list any more, and another may stand in its place.
    if (entry.users > 0 || this.#running.get(key) !== entry) return;
    if (entry.stale) {
      this.#stop(key, entry);
      return;
    }
    entry.stop = setTimeout(() => this.#stop(key, entry), IDLE_MS);
    entry.stop.unref?.();
  }

  #start(
    kind: Engine["kind"],
    extensions: boolean,
    loopback: boolean,
    onProgress: OnProgress,
  ): Entry {
    const signal = AbortSignal.any([this.#disposed.signal, AbortSignal.timeout(INSTALL_MS)]);
    const engine = this.core
      .engine(kind, extensions, onProgress, signal)
      .then((parts) => this.#launch(kind, parts, extensions, loopback));
    const entry: Entry = { engine, users: 0 };
    const key = keyOf(kind, extensions, loopback);
    this.#running.set(key, entry);
    const forget = () => {
      if (this.#running.get(key) === entry) this.#running.delete(key);
      // The one after a change of add-ons may run already.
      if (key === keyOf("camoufox", true) && !this.#running.has(key))
        this.core.notify("engine.closed", {});
    };
    engine.then((started) => started.browser.on("disconnected", forget), forget);
    return entry;
  }

  /** A browser that does not start with the extensions starts without them, and says so. */
  async #launch(
    kind: Engine["kind"],
    parts: EngineParts,
    extensions: boolean,
    loopback: boolean,
  ): Promise<Engine> {
    if (!extensions) return launchEngine(kind, parts, undefined, loopback);
    const without = async (reason: string | undefined) => {
      const engine = await launchEngine(kind, parts, undefined, loopback);
      if (kind === "camoufox") this.core.notify("engine.closed", {});
      engine.problems.push(
        `The browser did not start with the extensions (${reason}), so it runs without them.`,
      );
      return engine;
    };
    if (parts.problem) return without(parts.problem);
    return launchEngine(kind, parts, this.live, loopback).catch((error: unknown) =>
      without((error instanceof Error ? error.message : String(error)).split("\n")[0]),
    );
  }

  async dispose(): Promise<void> {
    this.#disposed.abort(new Error("The runtime stopped."));
    const entries = [...this.#running.values()];
    this.#running.clear();
    await Promise.all(
      entries.map(async (entry) => {
        clearTimeout(entry.stop);
        await entry.engine.then((engine) => engine.browser.close()).catch(() => undefined);
      }),
    );
  }
}
