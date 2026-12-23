import { readdir, readFile, rm, stat } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { MoveIdSchema, MoveManifestSchema, MoveSchema } from "../../shared/moves";
import { atomicWrite } from "../util/atomic";
import { Mutex } from "../util/mutex";
import { redact } from "../util/redact";

export const DAY_MS = 24 * 60 * 60_000;

/** A move as this daemon remembers it: what windows see, plus what it takes to go on with it. */
export const JournalSchema = MoveSchema.extend({
  include: z.string().array(),
  /** The folder is the scratch folder of its computer. */
  projectless: z.object({ from: z.boolean(), to: z.boolean() }),
  /** The target folder was made for this move. */
  newFolder: z.boolean(),
  manifest: MoveManifestSchema.nullable(),
  /** The person asked for the chat back. */
  taking: z.boolean(),
  /** The chat was given back while the target was away: it still has to hear that. */
  owes: z.boolean(),
  finishedAt: z.string().nullable(),
});
export type Journal = z.infer<typeof JournalSchema>;

export class MoveStore {
  readonly #dir: string;
  readonly #writes = new Mutex();

  constructor(
    private readonly profile: string,
    private readonly log: (line: string) => void,
  ) {
    this.#dir = join(profile, "computers", "moves");
  }

  save(journal: Journal) {
    const data = `${JSON.stringify(JournalSchema.parse(journal))}\n`;
    // One after the other: an older state must never replace a newer one.
    return this.#writes.run(() => atomicWrite(join(this.#dir, `${journal.id}.json`), data, 0o600));
  }

  /** Reads what is left, forgets what finished a day ago and packages nobody remembers. */
  async load(): Promise<Journal[]> {
    const journals: Journal[] = [];
    const known = new Set<string>();
    for (const file of await readdir(this.#dir).catch(() => [])) {
      const id = MoveIdSchema.safeParse(file.slice(0, -".json".length));
      if (!file.endsWith(".json") || !id.success) continue;
      known.add(id.data);
      try {
        const text = await readFile(join(this.#dir, file), "utf8");
        const journal = JournalSchema.parse(JSON.parse(text));
        const { finishedAt, owes } = journal;
        if (finishedAt && !owes && Date.now() - Date.parse(finishedAt) > DAY_MS)
          await rm(join(this.#dir, file), { force: true });
        else journals.push(journal);
      } catch (error) {
        this.log(`computers: move ${id.data}: ${redact(String(error))}`);
      }
    }
    await this.#sweep(known);
    return journals;
  }

  /** `<profile>/moves` holds the packages of both sides; only the orchestrating side has a journal. */
  async #sweep(known: ReadonlySet<string>) {
    const dir = join(this.profile, "moves");
    for (const name of await readdir(dir).catch(() => [])) {
      const [id = ""] = name.split(".");
      if (!MoveIdSchema.safeParse(id).success || known.has(id)) continue;
      const age = await stat(join(dir, name)).then(
        (entry) => Date.now() - entry.mtimeMs,
        () => 0,
      );
      if (age > DAY_MS) await rm(join(dir, name), { recursive: true, force: true });
    }
  }
}
