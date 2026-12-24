import { readdir, readFile, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { encodings } from "./private-data/secrets";

/** Keeps passwords that went into a page out of the files a browser call writes. */

const HIDDEN = "[saved password]";
/** A shorter value would blank ordinary words. */
const SHORTEST = 3;

/** The ways the passwords show up, longest first. */
export function passwordForms(passwords: ReadonlySet<string>): string[] {
  const forms = [...passwords].filter((password) => password.length >= SHORTEST).flatMap(encodings);
  return [...new Set(forms)].sort((a, b) => b.length - a.length);
}

/** Byte by byte, so that a saved binary body survives. */
async function maskFile(path: string, forms: readonly string[]): Promise<void> {
  let bytes: Buffer = await readFile(path);
  if (!forms.some((form) => bytes.includes(form))) return;
  for (const form of forms) {
    const parts: Buffer[] = [];
    let from = 0;
    for (let at = bytes.indexOf(form); at >= 0; at = bytes.indexOf(form, from)) {
      parts.push(bytes.subarray(from, at), Buffer.from(HIDDEN));
      from = at + Buffer.byteLength(form);
    }
    bytes = Buffer.concat([...parts, bytes.subarray(from)]);
  }
  await writeFile(path, bytes);
}

/** Cleans a saved file and whatever the call wrote into the chat's browser folder. */
export async function maskWritten(
  forms: readonly string[],
  written: { file?: string | undefined; folder: string; since: number },
): Promise<void> {
  const names = await readdir(written.folder, { recursive: true }).catch(() => []);
  const fresh = await Promise.all(
    names.map(async (name) => {
      const path = join(written.folder, name);
      const found = await stat(path).catch(() => undefined);
      return found?.isFile() && found.mtimeMs >= written.since - 1_000 ? path : undefined;
    }),
  );
  const paths = [...fresh, written.file].filter((path): path is string => path !== undefined);
  for (const path of paths) {
    await maskFile(path, forms).catch((error: NodeJS.ErrnoException) => {
      // A saveTo that was refused wrote nothing.
      if (error.code !== "ENOENT") throw error;
    });
  }
}
