import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { StartedBySchema } from "../../../shared/chats";
import { MoveMarkSchema } from "../../../shared/moves";
import type { SessionAttention, SessionSummary } from "../../core/services/storage";
import { atomicWrite } from "../../util/atomic";
import { redact } from "../../util/redact";
import { projectPaths, sessionPaths } from "../paths";

export const SESSION_INDEX_VERSION = 2;
/** What a move left on a chat; written by `move/mark.ts`, kept here so listings need not open it. */
export const MARK_FILE = "move.json";
const MovedSchema = MoveMarkSchema.pick({ state: true, peer: true });

interface SessionIndexFile {
  version: number;
  marks?: true;
  sessions: SessionSummary[];
}

export const summarySchema = z.object({
  id: z.string(),
  title: z.string(),
  customTitle: z.boolean().optional(),
  project: z.string(),
  createdAt: z.iso.datetime(),
  updatedAt: z.iso.datetime(),
  stopReason: z.enum(["done", "end", "stopped", "error", "max_turns", "budget"]).optional(),
  running: z.boolean().optional(),
  interrupted: z.boolean().optional(),
  messageCount: z.number().int().nonnegative(),
  tokens: z.number().int().nonnegative().optional(),
  lastPrompt: z.string(),
  startedBy: StartedBySchema.optional(),
  attention: z
    .object({ waiting: z.boolean(), acceptance: z.enum(["accepted", "stopped"]).optional() })
    .optional(),
  moved: MovedSchema.optional(),
});

const indexSchema = z.object({
  version: z.literal(SESSION_INDEX_VERSION),
  /** Absent in an index written before it kept `moved`. */
  marks: z.literal(true).optional(),
  sessions: z.array(summarySchema),
});

const locks = new Map<string, Promise<unknown>>();

export function serialized<T>(cwd: string, task: () => Promise<T>): Promise<T> {
  const previous = locks.get(cwd) ?? Promise.resolve();
  const next = previous.then(task, task);
  locks.set(
    cwd,
    next.catch(() => undefined),
  );
  return next;
}

export function sessionIndexPath(cwd: string): string {
  return join(projectPaths(cwd).flecten, "sessions", "index.json");
}

/** A mark that is missing or cannot be read says nothing. */
export async function movedSummary(
  cwd: string,
  sessionId: string,
): Promise<SessionSummary["moved"]> {
  try {
    const file = join(sessionPaths(cwd, sessionId).session, MARK_FILE);
    return MovedSchema.parse(JSON.parse(await readFile(file, "utf8")));
  } catch {
    return undefined;
  }
}

export async function withMoved(cwd: string, session: SessionSummary): Promise<SessionSummary> {
  const { moved: _moved, ...rest } = session;
  const moved = await movedSummary(cwd, session.id);
  return moved ? { ...rest, moved } : rest;
}

/** Call inside `serialized`. A chat the index does not have is read from its mark when scanned. */
export async function keepMoved(cwd: string, id: string, moved: SessionSummary["moved"]) {
  const sessions = await readIndexFile(cwd);
  const session = sessions?.find((entry) => entry.id === id);
  if (!sessions || !session) return;
  if (moved) session.moved = moved;
  else delete session.moved;
  await writeIndexFile(cwd, sessions);
}

/** What one session gained since the index was last written. */
interface Delta {
  messages: number;
  updatedAt?: string;
  waiting?: boolean | undefined;
  /** For a summary that has none yet. */
  attention?: SessionAttention;
}

const FLUSH_MS = 2000;
const unwritten = new Map<
  string,
  { sessions: Map<string, Delta>; timer?: ReturnType<typeof setTimeout> | undefined }
>();

/**
 * Keeps a change that may wait, so the index is not rewritten and synced for every message.
 * Every read and write of the index in this process includes it. A crash may lose the last two
 * seconds of message counts and times; the journal has them all. Call inside `serialized`.
 */
export function defer(cwd: string, id: string, change: Delta): void {
  const entry = unwritten.get(cwd) ?? { sessions: new Map<string, Delta>() };
  unwritten.set(cwd, entry);
  const delta = entry.sessions.get(id);
  entry.sessions.set(id, {
    ...delta,
    ...change,
    messages: (delta?.messages ?? 0) + change.messages,
  });
  if (entry.timer) return;
  entry.timer = setTimeout(() => {
    entry.timer = undefined;
    void serialized(cwd, () => flush(cwd)).catch(() => undefined);
  }, FLUSH_MS);
  entry.timer.unref();
}

async function flush(cwd: string): Promise<void> {
  if (!unwritten.has(cwd)) return;
  const sessions = await readIndexFile(cwd);
  // No readable index, for one because the folder is gone: the next listing scans the journals.
  if (sessions) await writeIndexFile(cwd, sessions);
  else unwritten.delete(cwd);
}

function withDelta(session: SessionSummary, delta: Delta | undefined): SessionSummary {
  if (!delta) return session;
  const { updatedAt, waiting } = delta;
  const attention = session.attention ?? delta.attention;
  return {
    ...session,
    messageCount: session.messageCount + delta.messages,
    ...(updatedAt && updatedAt > session.updatedAt ? { updatedAt } : {}),
    ...(attention
      ? { attention: { ...attention, ...(waiting === undefined ? {} : { waiting }) } }
      : {}),
  };
}

export async function readIndexFile(cwd: string): Promise<SessionSummary[] | undefined> {
  try {
    const text = await readFile(sessionIndexPath(cwd), "utf8");
    const { sessions, marks } = indexSchema.parse(JSON.parse(text) as SessionIndexFile);
    const current = sessions.map((session) =>
      withDelta(session, unwritten.get(cwd)?.sessions.get(session.id)),
    );
    if (marks) return current;
    const filled = await Promise.all(current.map((session) => withMoved(cwd, session)));
    await writeIndexFile(cwd, filled).catch(() => undefined);
    return filled;
  } catch {
    return undefined;
  }
}

export async function writeIndexFile(cwd: string, sessions: SessionSummary[]): Promise<void> {
  const body: SessionIndexFile = {
    version: SESSION_INDEX_VERSION,
    marks: true,
    sessions: sortSessions(sessions).map((session) => ({
      ...session,
      title: redact(session.title),
      lastPrompt: redact(session.lastPrompt),
    })),
  };
  await atomicWrite(sessionIndexPath(cwd), `${JSON.stringify(body, null, 2)}\n`, 0o600);
  // What was written came from a read that included the delta, or from the journals themselves.
  clearTimeout(unwritten.get(cwd)?.timer);
  unwritten.delete(cwd);
}

export function sortSessions(sessions: readonly SessionSummary[]): SessionSummary[] {
  return [...sessions].sort(
    (left, right) =>
      right.updatedAt.localeCompare(left.updatedAt) || left.id.localeCompare(right.id),
  );
}
