import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { MoveMark } from "../../shared/moves";
import { saveQueue } from "../store/queue";
import { movesDir } from "./folder";
import { findRepo, head, snapshot } from "./folder-state";
import { type Mark, readMark, writeMark } from "./mark";

export interface SettleHost {
  cwd: string;
  profile: string;
  /** Folder the chat works in. */
  workFolder(sessionId: string): Promise<string>;
  /** Refuses with `busy` while the chat still works, then lets it go. */
  release(sessionId: string): Promise<void>;
}

export interface SettleInput {
  sessionId: string;
  moveId: string;
  outcome: "left" | "stayed";
  to?: MoveMark["peer"] | undefined;
}

/** The state of the folder of a chat that leaves without having packed it: a move taken back. */
async function departure(folder: string): Promise<Mark["left"]> {
  const signal = AbortSignal.timeout(10 * 60_000);
  const repo = await findRepo(folder, signal);
  const tip = repo && (await head(repo));
  if (!repo || !tip) return null;
  const scratch = await mkdtemp(join(tmpdir(), "flecten-move-"));
  try {
    return { folder, tip, tree: (await snapshot(repo, join(scratch, "index"))).work };
  } finally {
    await rm(scratch, { recursive: true, force: true });
  }
}

/** Ends a move on the computer the chat was on. Repeats change nothing. */
export async function settleMove(host: SettleHost, input: SettleInput): Promise<void> {
  const { cwd } = host;
  const { sessionId, moveId, outcome } = input;
  const mark = await readMark(cwd, sessionId);
  if (mark?.id === moveId && mark.state !== "left") {
    if (outcome === "stayed") {
      if (mark.state === "leaving") await writeMark(cwd, sessionId, mark.previous ?? null);
    } else {
      // A copy that arrived is the older one when the other computer kept the chat after all.
      if (mark.state === "arrived") await host.release(sessionId);
      const { previous: _previous, ...kept } = mark;
      await writeMark(cwd, sessionId, {
        ...kept,
        state: "left",
        peer: input.to ?? mark.peer,
        left:
          mark.state === "arrived" ? await departure(await host.workFolder(sessionId)) : mark.left,
      });
      // The queue travelled with the chat.
      await saveQueue(cwd, sessionId, { version: 1, items: [] });
    }
  }
  await rm(movesDir(host.profile, moveId), { recursive: true, force: true });
}
