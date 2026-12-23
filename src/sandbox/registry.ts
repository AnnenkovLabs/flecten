import { mkdir, readdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";

const ID_PREFIX = "sb_";
const HEX = "0123456789abcdef";

/** What the harness remembers about a sandbox between runs. */
export const SandboxRecordSchema = z.object({
  id: z.string().min(1),
  /** Folder of the worktree. */
  path: z.string().min(1),
  branch: z.string().min(1),
  /** Commit the sandbox was cut from. */
  base: z.string().min(1),
  /** Top folder of the checkout the sandbox belongs to. */
  repo: z.string().min(1),
  commonDir: z.string().min(1),
  /** First port of the block leased to the sandbox. */
  port: z.number().int().positive(),
  createdAt: z.number().int().nonnegative(),
  owner: z.object({
    kind: z.enum(["subagent", "chat"]),
    /** Who works in it, for lists: a subagent role or a chat title. */
    label: z.string().max(200),
    sessionId: z.string().min(1).optional(),
  }),
  /** `finished` once its work is committed on the branch and nothing runs in it. */
  state: z.enum(["active", "finished"]),
  /** The changes were applied to the checkout, so the sandbox may go without a loss. */
  applied: z.boolean().optional(),
  /** A worktree the user made; removing the sandbox forgets it and leaves its files and branch. */
  external: z.boolean().optional(),
  /** Its branch existed before it or holds work a move brought here: removal keeps it. */
  keepBranch: z.boolean().optional(),
});
export type SandboxRecord = z.infer<typeof SandboxRecordSchema>;

/** Ids come from outside too; only the shape the harness generates names a record file. */
export function isSandboxId(id: string): boolean {
  if (!id.startsWith(ID_PREFIX)) return false;
  const rest = id.slice(ID_PREFIX.length);
  if (rest.length < 8 || rest.length > 32) return false;
  for (const char of rest) {
    if (!HEX.includes(char)) return false;
  }
  return true;
}

export function newSandboxId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(4));
  return `${ID_PREFIX}${[...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("")}`;
}

/** One JSON file per sandbox in the state folder of the project. */
export class SandboxRegistry {
  readonly #dir: string;

  constructor(dir: string) {
    this.#dir = dir;
  }

  async save(record: SandboxRecord): Promise<void> {
    await mkdir(this.#dir, { recursive: true });
    const file = join(this.#dir, `${record.id}.json`);
    const draft = `${file}.${process.pid}.tmp`;
    await writeFile(draft, `${JSON.stringify(record, null, 2)}\n`);
    await rename(draft, file);
  }

  async read(id: string): Promise<SandboxRecord | undefined> {
    if (!isSandboxId(id)) return undefined;
    const text = await readFile(join(this.#dir, `${id}.json`), "utf8").catch(() => undefined);
    if (text === undefined) return undefined;
    try {
      const parsed = SandboxRecordSchema.safeParse(JSON.parse(text));
      return parsed.success ? parsed.data : undefined;
    } catch {
      return undefined;
    }
  }

  async list(): Promise<SandboxRecord[]> {
    const names = await readdir(this.#dir).catch(() => [] as string[]);
    const records: SandboxRecord[] = [];
    for (const name of names) {
      if (!name.endsWith(".json")) continue;
      const record = await this.read(name.slice(0, -".json".length));
      if (record) records.push(record);
    }
    return records.sort(
      (left, right) => left.createdAt - right.createdAt || left.id.localeCompare(right.id),
    );
  }

  async delete(id: string): Promise<void> {
    if (isSandboxId(id)) await rm(join(this.#dir, `${id}.json`), { force: true });
  }
}
