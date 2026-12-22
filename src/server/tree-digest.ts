import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { join, relative } from "node:path";

/** The folders of a profile a migration moves: the Lines state and the lines' personal Atlas pages. */
export const MIGRATION_ROOTS = ["lines", join("atlas", "lines")];

/**
 * How many files the folders hold and one hash over their paths and bytes. Both ends of a move
 * compute it from the files on disk, so a file that arrived changed or missing shows as a different hash.
 */
export async function treeDigest(base: string, roots = MIGRATION_ROOTS) {
  const rows: string[] = [];
  for (const root of roots) {
    if (!existsSync(join(base, root))) continue;
    for (const entry of await readdir(join(base, root), { recursive: true, withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const file = join(entry.parentPath, entry.name);
      const hash = createHash("sha256")
        .update(await readFile(file))
        .digest("hex");
      rows.push(`${relative(base, file)}\0${hash}\n`);
    }
  }
  rows.sort();
  return { files: rows.length, sha256: createHash("sha256").update(rows.join("")).digest("hex") };
}
