import { z } from "zod";

const Line = z.object({ kind: z.enum(["ctx", "add", "del"]), text: z.string() });
const Change = z.object({
  path: z.string(),
  add: z.number(),
  del: z.number(),
  hunks: z.array(z.object({ lines: z.array(Line) })),
});
export type FileChange = z.infer<typeof Change>;

const Data = z.discriminatedUnion("kind", [
  Change.extend({ kind: z.literal("file") }),
  z.object({ kind: z.literal("patch"), files: z.array(Change) }),
]);

/** Adds the files a finished tool call changed, one entry per file. */
export function addChanges(into: Map<string, FileChange>, data: unknown): void {
  const parsed = Data.safeParse(data);
  if (!parsed.success) return;
  const files = parsed.data.kind === "file" ? [parsed.data] : parsed.data.files;
  for (const { path, add, del, hunks } of files) {
    const before = into.get(path);
    into.set(
      path,
      before
        ? { path, add: before.add + add, del: before.del + del, hunks: [...before.hunks, ...hunks] }
        : { path, add, del, hunks },
    );
  }
}
