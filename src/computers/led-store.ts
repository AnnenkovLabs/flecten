import { readFileSync, renameSync } from "node:fs";
import { join } from "node:path";
import { z } from "zod";
import { dropCommit } from "../move/code";
import { atomicWrite } from "../util/atomic";
import { Mutex } from "../util/mutex";
import { redact } from "../util/redact";
import { type LedEntry, LedEntrySchema } from "./led-wire";

const Stored = z.object({
  chats: z.array(LedEntrySchema),
  /** Folders made on other computers, by computer and the folder here. */
  folders: z.record(z.string(), z.string()),
});

export const folderKey = (computer: string, leaderCwd: string) => `${computer}\n${leaderCwd}`;

/** `<profile>/computers/led.json`: the chats led on other computers. */
export class LedStore {
  chats: LedEntry[] = [];
  folders: Record<string, string> = {};
  readonly #path: string;
  readonly #writing = new Mutex();

  constructor(
    profile: string,
    private readonly log: (line: string) => void,
  ) {
    this.#path = join(profile, "computers", "led.json");
    try {
      const stored = Stored.parse(JSON.parse(readFileSync(this.#path, "utf8")));
      this.chats = stored.chats;
      this.folders = stored.folders;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return;
      log(`led: ${redact(String(error))}`);
      // Kept aside: the next write would replace what it held.
      renameSync(this.#path, `${this.#path}.invalid-${crypto.randomUUID()}`);
    }
  }

  put(entry: LedEntry) {
    this.chats = [...this.chats.filter((known) => known.chat !== entry.chat), entry];
    return this.save();
  }

  async patch(chat: string, patch: Partial<LedEntry>) {
    const known = this.chats.find((entry) => entry.chat === chat);
    if (!known || Object.entries(patch).every(([key, value]) => known[key as never] === value))
      return;
    await this.put({ ...known, ...patch });
    // Nothing can be applied any more: the commit it would be read against may go.
    if (patch.base === null) await this.#release(known);
  }

  async remove(match: (entry: LedEntry) => boolean) {
    const gone = this.chats.filter(match);
    this.chats = this.chats.filter((entry) => !match(entry));
    await this.save();
    await Promise.all(gone.map((entry) => this.#release(entry)));
  }

  async #release({ base, chat, leaderCwd }: LedEntry) {
    if (!base) return;
    await dropCommit(leaderCwd, chat).catch((error: unknown) =>
      this.log(`led: ${redact(String(error))}`),
    );
  }

  /** A folder made there that was taken away again is not offered to the next start. */
  async forgetFolder(computer: string, leaderCwd: string, cwd: string) {
    const key = folderKey(computer, leaderCwd);
    if (this.folders[key] !== cwd) return;
    if (this.chats.some((entry) => entry.computer === computer && entry.cwd === cwd)) return;
    delete this.folders[key];
    await this.save();
  }

  /** Rejects when nothing was written: a request must not answer that it was kept. */
  save() {
    return this.#writing.run(() =>
      atomicWrite(
        this.#path,
        `${JSON.stringify({ chats: this.chats, folders: this.folders })}\n`,
        0o600,
      ),
    );
  }

  settled() {
    return this.#writing.run(async () => undefined);
  }
}
