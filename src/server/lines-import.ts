import { appendFile, mkdir, rename, rm, writeFile } from "node:fs/promises";
import { dirname, join, relative, resolve, sep } from "node:path";
import { z } from "zod";
import { MIGRATION_ROOTS, treeDigest } from "./tree-digest";

export const ImportSchema = z.object({
  files: z
    .array(
      z.object({
        path: z.string().min(1).max(1024),
        content: z.string(),
        append: z.boolean().optional(),
      }),
    )
    .max(2000),
  begin: z.boolean().optional(),
  /** The last chunk names what must have arrived: the number of files and their hash. */
  done: z.object({ files: z.number().int().nonnegative(), sha256: z.string() }).optional(),
});

/** Renames a folder that may not exist. */
const move = (from: string, to: string) =>
  rename(from, to).catch((error: unknown) => {
    if ((error as { code?: unknown }).code !== "ENOENT") throw error;
  });

/**
 * The server's side of a move of Lines. Chunks go to a staging folder; only when every file is
 * there and matches what the computer announced do they replace the server's own `lines/`, so a
 * move that breaks halfway leaves the running lines untouched.
 */
export class LinesImport {
  #active = false;

  constructor(
    private readonly options: {
      profile: string;
      /** The server already has lines of its own, or took lines before. */
      refused(): boolean;
      stopLines(): Promise<void>;
      startLines(): Promise<void>;
      migrated(): Promise<void>;
    },
  ) {}

  async run({ files, begin, done }: z.infer<typeof ImportSchema>) {
    const { profile } = this.options;
    const staging = join(profile, "import-staging");
    if (begin) {
      if (this.options.refused()) throw new Error("This server already has lines of its own.");
      await rm(staging, { recursive: true, force: true });
      await mkdir(staging, { recursive: true, mode: 0o700 });
      this.#active = true;
    }
    if (!this.#active) throw new Error("Start the move from the first chunk.");
    let stopped = false;
    try {
      for (const file of files) {
        const target = resolve(staging, file.path);
        const inside = MIGRATION_ROOTS.some((root) => {
          const path = relative(join(staging, root), target);
          return path !== "" && !path.startsWith("..") && !path.includes(`..${sep}`);
        });
        if (!inside) throw new Error(`${file.path} is outside lines/.`);
        await mkdir(dirname(target), { recursive: true, mode: 0o700 });
        if (file.append) await appendFile(target, file.content, { mode: 0o600 });
        else await writeFile(target, file.content, { mode: 0o600 });
      }
      if (!done) return {};
      const arrived = await treeDigest(staging);
      if (arrived.files !== done.files || arrived.sha256 !== done.sha256)
        throw new Error(
          `The lines did not arrive intact: ${done.files} files sent, ${arrived.files} matched.`,
        );
      await this.options.stopLines();
      stopped = true;
      // What the server had stays next to the new folders; nothing is deleted.
      const stamp = new Date().toISOString().slice(0, 19).replaceAll(":", "-");
      for (const root of MIGRATION_ROOTS) {
        const target = join(profile, root);
        await move(target, `${target}.before-import-${stamp}`);
        await mkdir(dirname(target), { recursive: true, mode: 0o700 });
        await move(join(staging, root), target);
      }
      await rm(staging, { recursive: true, force: true });
      this.#active = false;
      await this.options.migrated();
      await this.options.startLines();
      return arrived;
    } catch (error) {
      this.#active = false;
      await rm(staging, { recursive: true, force: true });
      if (stopped) await this.options.startLines().catch(() => undefined);
      throw error;
    }
  }
}
