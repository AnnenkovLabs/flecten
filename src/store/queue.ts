import { unlink } from "node:fs/promises";
import { dirname } from "node:path";
import type { SerializedQueue } from "../core/queue/types";
import { SerializedQueueSchema } from "../core/queue/types";
import { atomicWrite } from "../util/atomic";
import { syncDirectory } from "../util/durable";
import { readTolerant } from "./events/envelope";
import { sessionPaths } from "./paths";

/** Queue of a session as saved on disk, or undefined when there is none or it is unreadable. */
export async function loadQueue(
  cwd: string,
  sessionId: string,
): Promise<SerializedQueue | undefined> {
  const file = Bun.file(sessionPaths(cwd, sessionId).queue);
  if (!(await file.exists())) return undefined;
  try {
    const parsed = SerializedQueueSchema.safeParse(await file.json());
    return parsed.success ? parsed.data : undefined;
  } catch {
    return undefined;
  }
}

/** Atomic write: a crash in the middle leaves the previous queue, never half a file. */
export async function saveQueue(
  cwd: string,
  sessionId: string,
  queue: SerializedQueue,
): Promise<void> {
  const path = sessionPaths(cwd, sessionId).queue;
  if (queue.items.length === 0) {
    try {
      await unlink(path);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return;
      throw error;
    }
    await syncDirectory(dirname(path));
    return;
  }
  await atomicWrite(path, `${JSON.stringify(queue)}\n`);
}

/** Queue ids whose message reached the model, read from the session log. */
export async function deliveredQueueIds(cwd: string, sessionId: string): Promise<Set<string>> {
  const parentId = sessionId.endsWith("_worker") ? sessionId.slice(0, -7) : undefined;
  const [{ envelopes }, parentRead] = await Promise.all([
    readTolerant(sessionPaths(cwd, sessionId).events),
    parentId
      ? readTolerant(sessionPaths(cwd, parentId).events)
      : Promise.resolve({ envelopes: [] }),
  ]);
  const ids = new Set<string>();
  for (const { event } of envelopes) {
    if ((event.type === "session.started" || event.type === "steer.applied") && event.queueId) {
      ids.add(event.queueId);
    }
  }
  for (const { event } of parentRead.envelopes) {
    if (
      event.type === "worker.event" &&
      (event.event.type === "session.started" || event.event.type === "steer.applied") &&
      event.event.queueId
    ) {
      ids.add(event.event.queueId);
    }
  }
  return ids;
}

/**
 * The queue to give a restored session: items the log shows as delivered are dropped,
 * items that were mid-send go back to pending, so nothing is lost and nothing goes twice.
 */
export async function restoredQueue(
  cwd: string,
  sessionId: string,
): Promise<SerializedQueue | undefined> {
  const saved = await loadQueue(cwd, sessionId);
  if (!saved || saved.items.length === 0) return undefined;
  const delivered = await deliveredQueueIds(cwd, sessionId);
  const items = saved.items.flatMap((item) => {
    if (delivered.has(item.id)) return [];
    const { dispatchedAt: _, ...rest } = item;
    return [rest.state === "sending" ? { ...rest, state: "pending" as const } : rest];
  });
  return items.length === 0 ? undefined : { version: 1, items };
}
