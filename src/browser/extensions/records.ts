import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { BrowserExtensionSchema, ExtensionBuildSchema } from "../../../shared/browser-library";
import { atomicWrite } from "../../util/atomic";

/** The list of installed extensions, one file per profile. */

const BuildRecordSchema = ExtensionBuildSchema.omit({ pending: true }).extend({
  /** The store's id of this package, which recognises the extension when it comes again. */
  key: z.string(),
  /** Folder of the unpacked copy that its browser loads. */
  path: z.string(),
  popup: z.string().optional(),
  options: z.string().optional(),
  /** Changes with every install, so that a running browser knows its copy is old. */
  stamp: z.string(),
});
export type BuildRecord = z.infer<typeof BuildRecordSchema>;

const RecordSchema = BrowserExtensionSchema.extend({
  builds: z.array(BuildRecordSchema).min(1).max(2),
});
export type ExtensionRecord = z.infer<typeof RecordSchema>;

const FileSchema = z.object({ extensions: z.array(RecordSchema) });

export function openRecords(root: string) {
  const file = join(root, "index.json");
  let queue: Promise<unknown> = Promise.resolve();

  async function read(): Promise<ExtensionRecord[]> {
    const text = await readFile(file, "utf8").catch((error: NodeJS.ErrnoException) => {
      if (error.code === "ENOENT") return undefined;
      throw error;
    });
    return text === undefined ? [] : FileSchema.parse(JSON.parse(text)).extensions;
  }

  return {
    read,
    async find(id: string): Promise<ExtensionRecord> {
      const found = (await read()).find((record) => record.id === id);
      if (!found) throw new Error(`No extension ${id} is installed. List them first.`);
      return found;
    },
    // ponytail: writes are ordered within this process only; lock the file if two runtimes
    // start installing extensions at once.
    change(edit: (records: ExtensionRecord[]) => ExtensionRecord[]): Promise<void> {
      const next = queue.then(async () => {
        const records = edit(await read());
        await mkdir(root, { recursive: true });
        await atomicWrite(file, JSON.stringify({ extensions: records }, null, 2), 0o600);
      });
      queue = next.catch(() => undefined);
      return next;
    },
  };
}
