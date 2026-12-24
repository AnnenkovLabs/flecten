import { z } from "zod";
import undone from "../../prompts/lines/undone.md" with { type: "text" };
import { type LinesJournalEntry, LinesThreadSchema } from "../../shared/lines";
import { git } from "../sandbox/git";
import { localDateTime } from "../util/local-time";
import { Mutex } from "../util/mutex";
import { day } from "./files";
import { type Ledger, Watch } from "./ledger";
import type { Line } from "./line";
import { render } from "./memory";

export async function action(
  book: Ledger,
  source: string,
  reason: string,
  undo: LinesJournalEntry["undo"],
  shown: Pick<LinesJournalEntry, "act" | "title" | "note" | "project">,
) {
  book.entry({ kind: "action", source, reason, decision: "silent", undo, ...shown });
  await book.save("journal");
}

const Change = z.discriminatedUnion("op", [
  z.object({
    op: z.literal("thread"),
    data: z.object({ id: z.string(), previous: LinesThreadSchema.optional() }),
  }),
  z.object({
    op: z.literal("watch"),
    data: z.object({ id: z.string(), previous: Watch.optional() }),
  }),
  z.object({ op: z.literal("apply"), data: z.object({ project: z.string(), patch: z.string() }) }),
]);
const queue = new Mutex();
export function undo(line: Line, entryId: string) {
  return queue.run(async () => {
    const { book } = line;
    const entry = book.journal.find((e) => e.id === entryId);
    if (!entry?.undo || entry.undone || Date.now() - Date.parse(entry.at) > 7 * day)
      throw new Error("This action cannot be undone.");
    const change = Change.parse(entry.undo);
    switch (change.op) {
      case "thread": {
        const { id, previous } = change.data;
        const current = book.thread(id);
        if (previous) book.threads[book.threads.indexOf(current)] = previous;
        else {
          book.threads.splice(book.threads.indexOf(current), 1);
          book.channels.requested = book.channels.requested.filter((key) => key !== id);
        }
        await book.save("threads", "channels");
        break;
      }
      case "watch": {
        const { id, previous } = change.data;
        book.scouts.get(id)?.controller.abort();
        const index = book.watches.findIndex((w) => w.id === id);
        if (index !== -1) book.watches.splice(index, 1);
        if (previous) book.watches.splice(index === -1 ? book.watches.length : index, 0, previous);
        await book.save("watches");
        break;
      }
      case "apply": {
        const { project, patch } = change.data;
        const result = await git(project, ["apply", "-R", "--whitespace=nowarn", "-"], {
          input: patch,
        });
        if (!result.ok) throw new Error("The files changed since. Undo it by hand.");
        break;
      }
    }
    entry.undone = true;
    book.entry({
      kind: "action",
      act: "undone",
      decision: "silent",
      source: entry.source,
      background: false,
      reason: `Undone: ${entry.reason}`,
      notice: render(undone, { action: entry.reason, time: localDateTime() }),
    });
    await book.save("journal");
  }, line.signal);
}
