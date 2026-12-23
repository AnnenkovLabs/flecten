// Where plans are kept: `.flecten/plans/` in the folder the chat works in.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { atomicWrite } from "../../../util/atomic";
import { Mutex } from "../../../util/mutex";
import { redact } from "../../../util/redact";

/** One writer at a time: two section edits of one reply must not overwrite each other. */
export const planWrites = new Mutex();

/** The one plan being written in this chat. */
export const draftPath = (chatId: string) => `.flecten/plans/${chatId}.md`;
/** The version the user last commented on. */
export const reviewedPath = (chatId: string) => `.flecten/plans/${chatId}.reviewed.md`;
/** An approved plan stays as its own file. */
export const approvedPath = (chatId: string) =>
  `.flecten/plans/${chatId}-${new Date().toISOString().replaceAll(":", "-")}.md`;

export async function readPlan(cwd: string, path: string): Promise<string | undefined> {
  try {
    return await readFile(join(cwd, path), "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw error;
  }
}

export async function writePlan(
  cwd: string,
  path: string,
  markdown: string,
  signal?: AbortSignal,
): Promise<void> {
  await atomicWrite(join(cwd, path), `${redact(markdown).trimEnd()}\n`, undefined, signal);
}
