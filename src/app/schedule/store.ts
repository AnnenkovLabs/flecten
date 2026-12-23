import { readFile, rename } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { type ScheduleEntry, ScheduleEntrySchema } from "../../../shared/schedule";
import { projectPaths } from "../../store/paths";
import { atomicWrite } from "../../util/atomic";

const StoredSchema = z.object({ schedules: z.array(ScheduleEntrySchema) });

/** The entry had started when Flecten closed: a one-time entry has run, others say so. */
function recovered(entries: ScheduleEntry[]): ScheduleEntry[] {
  return entries.flatMap((entry) => {
    if (entry.lastRun?.outcome !== "running") return [entry];
    if (entry.at && !entry.nextRun) return [];
    return [{ ...entry, lastRun: { ...entry.lastRun, outcome: "interrupted" as const } }];
  });
}

/** The entries of this project, in `.flecten/schedules.json`. */
export class ScheduleStore {
  readonly #path: string;
  #state?: Promise<ScheduleEntry[]>;
  #writes: Promise<unknown> = Promise.resolve();

  constructor(cwd: string) {
    this.#path = join(projectPaths(cwd).flecten, "schedules.json");
  }

  async #load(): Promise<ScheduleEntry[]> {
    try {
      return recovered(
        StoredSchema.parse(JSON.parse(await readFile(this.#path, "utf8"))).schedules,
      );
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT")
        await rename(this.#path, `${this.#path}.invalid-${crypto.randomUUID()}`);
      return [];
    }
  }

  async list(): Promise<ScheduleEntry[]> {
    await this.#writes;
    this.#state ??= this.#load();
    return this.#state;
  }

  /** Edits run one after another; resolves true when the file changed. */
  change(edit: (entries: ScheduleEntry[]) => ScheduleEntry[]): Promise<boolean> {
    const task = this.#writes.then(async () => {
      this.#state ??= this.#load();
      const before = await this.#state;
      const next = edit(structuredClone(before));
      if (JSON.stringify(before) === JSON.stringify(next)) return false;
      await atomicWrite(this.#path, `${JSON.stringify({ schedules: next })}\n`);
      this.#state = Promise.resolve(next);
      return true;
    });
    this.#writes = task.catch(() => undefined);
    return task;
  }

  settled() {
    return this.#writes;
  }
}
