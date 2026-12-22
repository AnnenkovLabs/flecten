import { existsSync, readdirSync, readFileSync, renameSync } from "node:fs";
import { join, relative } from "node:path";
import { z } from "zod";
import { MIGRATION_ROOTS, treeDigest } from "./tree-digest";

/** One command carries at most this many characters of file text; escaping can make each six bytes, far below the 4 MB frame limit. */
const CHUNK_CHARS = 500_000;
/** The server accepts this many files in one command. */
const CHUNK_FILES = 2000;
const Confirmed = z.object({ files: z.number(), sha256: z.string() });

interface Part {
  path: string;
  content: string;
  append?: boolean;
}

/** Everything under `<profile>/lines` and the personal Atlas `lines` folder, long files in pieces. */
function parts(profile: string): Part[] {
  const out: Part[] = [];
  for (const root of MIGRATION_ROOTS.map((name) => join(profile, name))) {
    if (!existsSync(root)) continue;
    for (const entry of readdirSync(root, { recursive: true, withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const path = relative(profile, join(entry.parentPath, entry.name));
      const text = readFileSync(join(profile, path), "utf8");
      for (let start = 0; start === 0 || start < text.length; start += CHUNK_CHARS)
        out.push({
          path,
          content: text.slice(start, start + CHUNK_CHARS),
          ...(start > 0 ? { append: true } : {}),
        });
    }
  }
  return out;
}

/**
 * Sends the Lines state of this computer to the server. Only after the server has confirmed that
 * the number of files and their hash match does the local folder get renamed to
 * `lines.moved-<date and time>`; it is the backup and is never deleted. Any failure before that
 * leaves the local folder as it was. `send` carries one command to the server over the link.
 */
export async function migrateLines(
  profile: string,
  send: (command: Record<string, unknown>) => Promise<unknown>,
) {
  if (!existsSync(join(profile, "lines")))
    throw new Error("There is no Lines on this computer to move.");
  const expected = await treeDigest(profile);
  const chunks: Part[][] = [[]];
  let size = 0;
  for (const part of parts(profile)) {
    const last = chunks.at(-1)?.length ?? 0;
    if (last && (size + part.content.length > CHUNK_CHARS || last >= CHUNK_FILES)) {
      chunks.push([]);
      size = 0;
    }
    chunks.at(-1)?.push(part);
    size += part.content.length;
  }
  let confirmed: unknown;
  for (const [index, files] of chunks.entries())
    confirmed = await send({
      type: "server.import",
      files,
      ...(index === 0 ? { begin: true } : {}),
      ...(index === chunks.length - 1 ? { done: expected } : {}),
    });
  const arrived = Confirmed.safeParse(confirmed);
  if (
    !arrived.success ||
    arrived.data.files !== expected.files ||
    arrived.data.sha256 !== expected.sha256
  )
    throw new Error("The server did not confirm that all lines arrived. Nothing was moved.");
  // Linking paused the local lines and that pause came along; the person did not ask for it.
  await send({ type: "lines.resume" }).catch(() => undefined);
  const stamp = new Date().toISOString().slice(0, 19).replaceAll(":", "-");
  renameSync(join(profile, "lines"), join(profile, `lines.moved-${stamp}`));
}
