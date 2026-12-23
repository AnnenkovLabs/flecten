import { readFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { type MoveMark, MoveMarkSchema } from "../../shared/moves";
import { keepMoved, MARK_FILE, serialized } from "../store/events/summary-index";
import { sessionPaths } from "../store/paths";
import { atomicWrite } from "../util/atomic";
import { MoveError } from "./error";

/** `move.json` of a session, with what only this computer needs to remember. */
const KeptSchema = MoveMarkSchema.extend({
  submodules: z.boolean().optional(),
  /** Ignored files that left with the chat. */
  /** The branch the work had where it came from, when it got another name here. */
  renamed: z.object({ from: z.string().nullable(), to: z.string() }).optional(),
  carried: z.array(z.string()).optional(),
});
const MarkSchema = KeptSchema.extend({
  /** The mark a `leaving` chat had before, to give it back when the move fails. */
  previous: KeptSchema.nullable().optional(),
});
export type Mark = z.infer<typeof MarkSchema>;
export { MARK_FILE };

export function markPath(cwd: string, sessionId: string): string {
  return join(sessionPaths(cwd, sessionId).session, MARK_FILE);
}

/** A damaged mark throws: a chat that may have moved never runs on a guess. */
export async function readMark(cwd: string, sessionId: string): Promise<Mark | undefined> {
  const text = await readFile(markPath(cwd, sessionId), "utf8").catch(
    (error: NodeJS.ErrnoException) => {
      if (error.code === "ENOENT") return undefined;
      throw error;
    },
  );
  return text === undefined ? undefined : MarkSchema.parse(JSON.parse(text));
}

export function writeMark(cwd: string, sessionId: string, mark: Mark | null): Promise<void> {
  // One lock with the chat list, so a listing or a rescan never sees the two apart.
  return serialized(cwd, async () => {
    const path = markPath(cwd, sessionId);
    if (!mark) {
      await rm(path, { force: true });
      return keepMoved(cwd, sessionId, undefined);
    }
    const text = `${JSON.stringify(MarkSchema.parse(mark))}\n`;
    // The list is told first: a crash in between leaves a name that listing checks against the file.
    await keepMoved(cwd, sessionId, { state: mark.state, peer: mark.peer });
    await atomicWrite(path, text, 0o600);
  });
}

/** Refuses a turn or a history change on a chat whose live copy is elsewhere. */
export async function assertStays(
  cwd: string,
  sessionId: string,
  states: readonly MoveMark["state"][] = ["leaving", "left"],
): Promise<void> {
  const mark = await readMark(cwd, sessionId);
  if (mark && states.includes(mark.state))
    throw new MoveError(
      "chat_moved",
      mark.state === "leaving"
        ? `This chat is moving to ${mark.peer.name}.`
        : `This chat moved to ${mark.peer.name}. Continue it there.`,
    );
}
