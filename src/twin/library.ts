import { mkdir, readdir, readFile, rm, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { z } from "zod";
import { productEnv } from "../../shared/environment.cjs";
import { TwinEntrySchema } from "../../shared/twin";
import { atomicWrite } from "../util/atomic";
import { libraryFiles } from "./library-view";

const MAX_BYTES = 32 * 1024 * 1024;
const LOCK_WAIT_MS = 5_000;
const LOCK_STALE_MS = 15_000;

const LibrarySchema = z
  .object({
    version: z.literal(1),
    entries: z.array(TwinEntrySchema),
    processed: z.array(z.string().max(64)).max(50_000),
  })
  .strict();
export type TwinLibraryContent = Omit<z.infer<typeof LibrarySchema>, "version">;

/** One person has one Twin, so the library lives in the profile and not in a project. */
export function twinHome(home?: string): string {
  const override = productEnv("TWIN_HOME")?.trim();
  if (override) return resolve(override);
  const stateDir = productEnv("STATE_DIR")?.trim();
  if (stateDir) return join(resolve(stateDir), "twin");
  if (home) return join(home, ".flecten", "twin");
  return join(productEnv("PROFILE")?.trim() || join(homedir(), ".flecten"), "twin");
}

/** Cases shared by every project of this profile, with a readable copy Twin can walk. */
export class TwinLibrary {
  readonly folder: string;
  readonly #path: string;
  readonly #lock: string;
  #stamp = "";

  constructor(root: string) {
    this.#path = join(root, "library.json");
    this.#lock = join(root, "library.lock");
    this.folder = join(root, "library");
  }

  async read(): Promise<TwinLibraryContent> {
    let text: string;
    try {
      const info = await stat(this.#path);
      if (!info.isFile() || info.size > MAX_BYTES)
        throw new Error("Twin library exceeds its storage boundary");
      this.#stamp = `${info.mtimeMs}:${info.size}`;
      text = await readFile(this.#path, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return { entries: [], processed: [] };
      throw error;
    }
    const { entries, processed } = LibrarySchema.parse(JSON.parse(text));
    return { entries, processed };
  }

  /** The content another project saved since our last read, or undefined when nothing moved. */
  async changed(): Promise<TwinLibraryContent | undefined> {
    const info = await stat(this.#path).catch(() => undefined);
    if (!info || `${info.mtimeMs}:${info.size}` === this.#stamp) return undefined;
    return this.read();
  }

  /** Read, change and replace under a lock: two projects never overwrite each other's cases. */
  async update(
    change: (current: TwinLibraryContent) => TwinLibraryContent,
    signal?: AbortSignal,
  ): Promise<TwinLibraryContent> {
    await mkdir(dirname(this.#path), { recursive: true, mode: 0o700 });
    const release = await this.#acquire(signal);
    try {
      const next = change(await this.read());
      const parsed = LibrarySchema.parse({ version: 1, ...next });
      await atomicWrite(this.#path, `${JSON.stringify(parsed)}\n`, 0o600, signal);
      const info = await stat(this.#path);
      this.#stamp = `${info.mtimeMs}:${info.size}`;
      await this.publish(parsed.entries);
      return { entries: parsed.entries, processed: parsed.processed };
    } finally {
      await release();
    }
  }

  /** Mirrors the entries as Markdown. The JSON stays the only source of truth. */
  async publish(entries: TwinLibraryContent["entries"]): Promise<void> {
    await mkdir(this.folder, { recursive: true, mode: 0o700 });
    const files = libraryFiles(entries);
    const existing = await readdir(this.folder, { recursive: true, withFileTypes: true });
    for (const item of existing) {
      if (!item.isFile()) continue;
      const path = join(item.parentPath, item.name);
      if (!files.has(relative(this.folder, path).split(sep).join("/"))) await rm(path);
    }
    for (const [name, content] of files) {
      const path = join(this.folder, name);
      if ((await readFile(path, "utf8").catch(() => undefined)) === content) continue;
      await atomicWrite(path, content, 0o600);
    }
  }

  async #acquire(signal?: AbortSignal): Promise<() => Promise<void>> {
    const deadline = Date.now() + LOCK_WAIT_MS;
    for (;;) {
      signal?.throwIfAborted();
      try {
        await mkdir(this.#lock);
        return () => rm(this.#lock, { recursive: true, force: true });
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
      }
      const held = await stat(this.#lock).catch(() => undefined);
      if (held && Date.now() - held.mtimeMs > LOCK_STALE_MS) {
        await rm(this.#lock, { recursive: true, force: true });
        continue;
      }
      if (Date.now() > deadline)
        throw new Error("Twin library is busy in another project. Try again in a moment.");
      await delay(25, undefined, signal ? { signal } : {});
    }
  }
}
