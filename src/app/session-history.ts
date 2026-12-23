import { readdir, rm, stat } from "node:fs/promises";
import { join } from "node:path";
import type { HarnessConfig } from "../config/schema";
import { deleteSession, isValidSessionId, listSessions } from "../store/events/index";
import { loadQueue } from "../store/queue";
import type { AppService } from "./service-types";
import type { SessionStorage } from "./session-storage";

const DAY_MS = 86_400_000;

/** Retention archives finished tasks first; only already archived tasks expire permanently. */
export async function maintainSessionHistory(
  cwd: string,
  policy: HarnessConfig["sessions"],
  protectedSession: (id: string) => boolean,
  closeSession: (id: string) => Promise<void>,
  now = Date.now(),
  storage?: Pick<import("./session-storage").SessionStorage, "list" | "delete">,
): Promise<void> {
  if (!policy) return;
  const sessions = await (storage ? storage.list() : listSessions(cwd));
  const cutoff = now - policy.retentionDays * DAY_MS;
  for (const [index, session] of sessions.entries()) {
    if (session.running || session.interrupted || protectedSession(session.id)) continue;
    if (session.moved?.state === "leaving") continue;
    if (index < policy.maxSessions && Date.parse(session.updatedAt) >= cutoff) continue;
    if ((await loadQueue(cwd, session.id))?.items.length) continue;
    await closeSession(session.id);
    if (!protectedSession(session.id))
      await (storage ? storage.delete(session.id) : deleteSession(cwd, session.id));
  }

  const expired = await expiredTrash(
    join(cwd, ".flecten", "trash"),
    now - policy.trashDays * DAY_MS,
  );
  for (const path of expired) await rm(path, { recursive: true });
}

/** Deleted chats whose folder reached the trash before `cutoff`. */
export async function expiredTrash(trashRoot: string, cutoff: number): Promise<string[]> {
  const trash = await readdir(trashRoot, { withFileTypes: true }).catch((error: unknown) => {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw error;
  });
  const expired: string[] = [];
  for (const entry of trash) {
    if (!entry.isDirectory() || !isValidSessionId(entry.name)) continue;
    const path = join(trashRoot, entry.name);
    if ((await stat(path)).mtimeMs < cutoff) expired.push(path);
  }
  return expired;
}

/** Owns retention serialization and the same backend used by live sessions. */
export function sessionRetention(
  cwd: string,
  policy: () => HarnessConfig["sessions"],
  pool: import("./session-pool").SessionPool,
  storage: import("./session-storage").SessionStorage,
  forget: (id: string) => void | Promise<void>,
) {
  let pending: Promise<void> = Promise.resolve();
  return {
    maintain() {
      const busy = (id: string) =>
        pool
          .activity()
          .some(
            (task) =>
              task.sessionId === id &&
              (task.running || task.queue > 0 || task.jobs > 0 || task.approvals > 0),
          );
      pending = pending
        .catch(() => undefined)
        .then(() =>
          maintainSessionHistory(
            cwd,
            policy(),
            busy,
            async (id) => {
              await pool.close(id);
              await storage.close(id);
              await forget(id);
            },
            undefined,
            storage,
          ),
        );
      return pending;
    },
    settled: () => pending.catch(() => undefined),
  };
}

/** Read, find, copy and delete finished chats of this project. */
export function savedSessions(
  retention: { maintain(): Promise<unknown> },
  pool: { busy(id: string): boolean; close(id: string): Promise<void> },
  logs: Pick<SessionStorage, "list" | "read" | "fork" | "close" | "delete">,
  forget: (id: string) => void | Promise<void>,
): Pick<
  AppService,
  "listSessions" | "searchSessions" | "readSession" | "forkSession" | "deleteSession"
> {
  return {
    listSessions: async (options) => {
      await retention.maintain();
      return logs.list(options);
    },
    searchSessions: async (query, options) => {
      await retention.maintain();
      return logs.list({ ...options, query });
    },
    readSession: (id) => logs.read(id),
    forkSession: (id, options) => logs.fork(id, options),
    async deleteSession(id, input) {
      if (!(input === true || (typeof input === "object" && input.confirm === true)))
        throw new Error("delete requires confirm: true");
      if (pool.busy(id)) throw new Error("Stop the active run before deleting this task.");
      await pool.close(id);
      await logs.close(id);
      const result = await logs.delete(id);
      await forget(id);
      return result;
    },
  };
}
