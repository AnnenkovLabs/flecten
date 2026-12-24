import type { Extensions } from "./extensions";
import { camoufoxBinary, chromeBinary, type InstallOptions } from "./install";
import { type Engine, launchEngine } from "./launch";

/**
 * One browser process of each kind, and one of each without extensions, started on first use
 * and stopped when nobody needs it.
 */

const IDLE_MS = 5 * 60_000;
const INSTALL_MS = 30 * 60_000;

interface Entry {
  engine: Promise<Engine>;
  users: number;
  stop?: ReturnType<typeof setTimeout>;
  /** Started before a change of add-ons: stops as soon as nobody uses it. */
  stale?: boolean;
}

const keyOf = (kind: Engine["kind"], extensions: boolean) => (extensions ? kind : `${kind} clean`);

export class Engines {
  readonly #running = new Map<string, Entry>();
  readonly #disposed = new AbortController();

  constructor(
    private readonly dir: string,
    private readonly extensions: Extensions,
  ) {
    extensions.onRestartNeeded(() => this.#retire("camoufox"));
  }

  #retire(key: string): void {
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

  /** Takes a share of the browser; `release` gives it back. */
  async acquire(
    kind: Engine["kind"],
    extensions: boolean,
    onProgress: InstallOptions["onProgress"],
    signal: AbortSignal,
  ): Promise<Engine> {
    const entry =
      this.#running.get(keyOf(kind, extensions)) ?? this.#start(kind, extensions, onProgress);
    clearTimeout(entry.stop);
    entry.users += 1;
    const cancelled = Promise.withResolvers<never>();
    const cancel = () => cancelled.reject(signal.reason);
    signal.addEventListener("abort", cancel, { once: true });
    try {
      signal.throwIfAborted();
      // A cancelled call leaves the download running for the next one.
      return await Promise.race([entry.engine, cancelled.promise]);
    } catch (error) {
      this.release(kind, extensions);
      throw error;
    } finally {
      signal.removeEventListener("abort", cancel);
    }
  }

  release(kind: Engine["kind"], extensions: boolean): void {
    const key = keyOf(kind, extensions);
    const entry = this.#running.get(key);
    if (!entry) return;
    entry.users -= 1;
    if (entry.users > 0) return;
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
    onProgress: InstallOptions["onProgress"],
  ): Entry {
    const install = kind === "camoufox" ? camoufoxBinary : chromeBinary;
    const signal = AbortSignal.any([this.#disposed.signal, AbortSignal.timeout(INSTALL_MS)]);
    const engine = install({ dir: this.dir, signal, onProgress }).then((path) =>
      this.#launch(kind, path, extensions),
    );
    const entry: Entry = { engine, users: 0 };
    const key = keyOf(kind, extensions);
    this.#running.set(key, entry);
    const forget = () => {
      if (this.#running.get(key) === entry) this.#running.delete(key);
    };
    engine.then((started) => started.browser.on("disconnected", forget), forget);
    return entry;
  }

  /** A browser that does not start with the extensions starts without them, and says so. */
  async #launch(kind: Engine["kind"], path: string, extensions: boolean): Promise<Engine> {
    if (!extensions) return launchEngine(kind, path);
    return launchEngine(kind, path, this.extensions).catch(async (error: unknown) => {
      const engine = await launchEngine(kind, path);
      const reason = (error instanceof Error ? error.message : String(error)).split("\n")[0];
      engine.problems.push(
        `The browser did not start with the extensions (${reason}), so it runs without them.`,
      );
      return engine;
    });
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
