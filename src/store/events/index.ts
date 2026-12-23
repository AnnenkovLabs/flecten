import { randomUUID } from "node:crypto";
import { cp, mkdir, stat, utimes } from "node:fs/promises";
import { basename, join } from "node:path";
import type { Event } from "../../core/types";
import { atomicWrite, renameWithRetry } from "../../util/atomic";
import { newId } from "../../util/ids";
import { redact } from "../../util/redact";
import { copyPageArchive } from "../pages";
import { projectPaths, sessionPaths } from "../paths";
import { archiveSessionScratch } from "../session-scratch";
import { projectBranches } from "./branches";
import { readTolerant } from "./envelope";
import { assertForkOptions, type ForkSessionOptions, forkCutoff, forkLines } from "./fork";
import {
  applyAttention,
  applyLifecycle,
  isValidSessionId,
  listSessionIds,
  scanSession,
  scanSessions,
  titleFromPrompt,
} from "./session-scan";
import {
  defer,
  readIndexFile,
  serialized,
  sortSessions,
  withMoved,
  writeIndexFile,
} from "./summary-index";

export type { SessionListOptions, SessionSummary } from "../../core/services/storage";
export type { ForkSessionOptions } from "./fork";
export { applyAttention, isValidSessionId, scanSessions } from "./session-scan";
export { SESSION_INDEX_VERSION, sessionIndexPath, summarySchema } from "./summary-index";

import type {
  SessionAttention,
  SessionListOptions,
  SessionSummary,
} from "../../core/services/storage";

function errorOf(error: unknown): Error {
  return error instanceof Error ? error : new Error(String(error));
}

export function assertSessionId(id: string): void {
  if (!isValidSessionId(id)) throw new Error("invalid session id");
}

async function loadForWrite(cwd: string): Promise<SessionSummary[]> {
  return (await readIndexFile(cwd)) ?? scanSessions(cwd);
}

async function indexedSessions(cwd: string): Promise<SessionSummary[]> {
  const indexed = await readIndexFile(cwd);
  if (!indexed) {
    const scanned = await scanSessions(cwd);
    await writeIndexFile(cwd, scanned).catch(() => undefined);
    return sortSessions(scanned);
  }

  const known = new Set(indexed.map((session) => session.id));
  const missing = (await listSessionIds(cwd)).filter((id) => !known.has(id));
  if (missing.length === 0) return sortSessions(indexed);

  const legacy = await Promise.all(missing.map((id) => scanSession(cwd, id)));
  const merged = [
    ...indexed,
    ...legacy.filter((session): session is SessionSummary => session !== undefined),
  ];
  if (merged.length > indexed.length) await writeIndexFile(cwd, merged).catch(() => undefined);
  return sortSessions(merged);
}

function applyOptions(
  sessions: readonly SessionSummary[],
  options: SessionListOptions,
): SessionSummary[] {
  const needle = options.query?.trim().toLocaleLowerCase("ru") ?? "";
  const matched = needle
    ? sessions.filter((session) =>
        [session.id, session.title, session.project, session.lastPrompt].some((value) =>
          value.toLocaleLowerCase("ru").includes(needle),
        ),
      )
    : [...sessions];
  const offset = Math.max(0, Math.trunc(options.offset ?? 0));
  const limit =
    options.limit === undefined ? matched.length : Math.max(0, Math.trunc(options.limit));
  return matched.slice(offset, offset + limit).map((session) => ({
    ...session,
    title: redact(session.title),
    lastPrompt: redact(session.lastPrompt),
  }));
}

export async function listSessions(
  cwd: string,
  options: SessionListOptions = {},
): Promise<SessionSummary[]> {
  const sessions = await serialized(cwd, () => indexedSessions(cwd));
  // The index names the moved chats; only their marks are opened, so a stale name never shows.
  return Promise.all(
    applyOptions(sessions, options).map((session) =>
      session.moved ? withMoved(cwd, session) : session,
    ),
  );
}

/** Reads, once, the journals of summaries written before `attention` existed. */
export async function backfillAttention(cwd: string, signal: AbortSignal): Promise<void> {
  for (const { id, attention } of await listSessions(cwd)) {
    if (attention) continue;
    signal.throwIfAborted();
    // One at a time: a running chat records its events in between.
    await serialized(cwd, async () => {
      const found = (await scanSession(cwd, id))?.attention;
      if (found) defer(cwd, id, { messages: 0, waiting: undefined, attention: found });
    });
  }
}

export async function recordSessionEvent(cwd: string, event: Event): Promise<void> {
  const id = event.sessionId;
  if (!id || !isValidSessionId(id)) return;
  if (event.type === "history.selected" || event.type === "history.edited") {
    await serialized(cwd, async () => {
      const [sessions, rescanned] = await Promise.all([loadForWrite(cwd), scanSession(cwd, id)]);
      if (!rescanned) return;
      const index = sessions.findIndex((session) => session.id === id);
      if (index >= 0) sessions[index] = rescanned;
      else sessions.push(rescanned);
      await writeIndexFile(cwd, sessions);
    });
    return;
  }
  if (event.type === "message.finished") {
    await serialized(cwd, async () =>
      defer(cwd, id, { messages: 1, updatedAt: new Date().toISOString() }),
    );
    return;
  }
  if (event.type === "session.state" || event.type === "worker.acceptance") {
    await serialized(cwd, async () => {
      const change: SessionAttention = { waiting: false };
      applyAttention(change, event);
      // A closed question may wait; an opened one and an acceptance are written at once.
      if (event.type === "session.state" && !change.waiting) {
        defer(cwd, id, { messages: 0, waiting: false });
        return;
      }
      const sessions = await loadForWrite(cwd);
      const attention = sessions.find((session) => session.id === id)?.attention;
      if (!attention) return;
      const before = JSON.stringify(attention);
      applyAttention(attention, event);
      if (JSON.stringify(attention) !== before) await writeIndexFile(cwd, sessions);
    });
    return;
  }
  if (
    event.type !== "session.started" &&
    event.type !== "session.titled" &&
    event.type !== "session.finished" &&
    event.type !== "run.interrupted"
  ) {
    return;
  }

  await serialized(cwd, async () => {
    const sessions = await loadForWrite(cwd);
    const index = sessions.findIndex((session) => session.id === id);
    const current = index >= 0 ? sessions[index] : undefined;
    const now = new Date().toISOString();

    let next: SessionSummary;
    if (!current) {
      if (event.type !== "session.started") return;
      next = {
        id,
        title: titleFromPrompt(event.prompt, id),
        project: basename(cwd),
        createdAt: now,
        updatedAt: now,
        messageCount: 0,
        tokens: 0,
        lastPrompt: redact(event.prompt),
        ...(event.startedBy ? { startedBy: event.startedBy } : {}),
        attention: { waiting: false },
      };
    } else {
      next = { ...current, updatedAt: now };
      if (event.type === "session.started") {
        next.project = basename(cwd);
        if (!event.internal && !event.resumed && !event.continuation)
          next.lastPrompt = redact(event.prompt);
      } else if (event.type === "session.titled") {
        const clean = redact(event.title.trim()).slice(0, 72);
        if (clean && (event.source === "user" || !current.customTitle)) {
          next.title = clean;
          if (event.source === "user") next.customTitle = true;
        }
      } else if (event.type === "session.finished") {
        next.tokens = (current.tokens ?? 0) + event.result.usage.input + event.result.usage.output;
      }
    }
    applyLifecycle(next, event);
    if (next.attention) applyAttention(next.attention, event);

    if (index >= 0) sessions[index] = next;
    else sessions.push(next);
    await writeIndexFile(cwd, sessions);
  });
}

export async function renameSession(
  cwd: string,
  id: string,
  title: string,
  source: "user" | "auto" = "user",
): Promise<SessionSummary> {
  assertSessionId(id);
  const clean = redact(title.trim()).slice(0, 72);
  if (!clean) throw new Error("title is required");

  return serialized(cwd, async () => {
    const sessions = await loadForWrite(cwd);
    const index = sessions.findIndex((session) => session.id === id);
    let record = index >= 0 ? sessions[index] : await scanSession(cwd, id);
    if (!record) throw new Error(`unknown session: ${id}`);
    if (source === "auto" && record.customTitle) return record;
    record = {
      ...record,
      title: clean,
      ...(source === "user" ? { customTitle: true } : {}),
      updatedAt: new Date().toISOString(),
    };
    if (index >= 0) sessions[index] = record;
    else sessions.push(record);
    await writeIndexFile(cwd, sessions);
    return record;
  });
}

async function sessionRecord(cwd: string, id: string): Promise<SessionSummary | undefined> {
  const sessions = await loadForWrite(cwd);
  return sessions.find((session) => session.id === id) ?? (await scanSession(cwd, id));
}

export async function deleteSession(
  cwd: string,
  id: string,
): Promise<{ id: string; trash: string }> {
  assertSessionId(id);
  const paths = sessionPaths(cwd, id);
  const info = await stat(paths.session).catch(() => undefined);
  if (!info?.isDirectory()) throw new Error(`unknown session: ${id}`);

  return serialized(cwd, async () => {
    const trashRoot = join(projectPaths(cwd).flecten, "trash");
    await mkdir(trashRoot, { recursive: true });
    let trash = join(trashRoot, id);
    if (await stat(trash).catch(() => undefined)) {
      trash = join(trashRoot, `${id}-${Date.now().toString(36)}-${randomUUID().slice(0, 8)}`);
    }
    await renameWithRetry(paths.session, trash);
    await archiveSessionScratch(cwd, id, trash);
    const deletedAt = new Date();
    await utimes(trash, deletedAt, deletedAt);

    const sessions = await loadForWrite(cwd);
    const remaining = sessions.filter((session) => session.id !== id);
    if (remaining.length !== sessions.length) await writeIndexFile(cwd, remaining);
    return { id, trash };
  });
}

export async function forkSession(
  cwd: string,
  sourceId: string,
  options: ForkSessionOptions = {},
): Promise<SessionSummary> {
  assertSessionId(sourceId);
  assertForkOptions(options);

  const source = await serialized(cwd, () => sessionRecord(cwd, sourceId));
  if (!source) throw new Error(`unknown session: ${sourceId}`);

  const { envelopes: rawEnvelopes } = await readTolerant(sessionPaths(cwd, sourceId).events);
  const envelopes = projectBranches(rawEnvelopes).envelopes;
  if (envelopes.length === 0) throw new Error(`session ${sourceId} has no events`);

  const cutoff = forkCutoff(envelopes, options, sourceId);
  const selected = envelopes.filter(
    (envelope) => envelope.seq <= cutoff && envelope.event.type !== "session.finished",
  );
  if (selected.length === 0) throw new Error(`nothing to fork from session ${sourceId}`);

  const id = newId("s_fork");
  const target = sessionPaths(cwd, id);
  const sourcePaths = sessionPaths(cwd, sourceId);
  const { lines, messageCount } = forkLines(selected, id, sourceId, {
    source: sourcePaths,
    target,
  });
  await mkdir(target.session, { recursive: true });
  await cp(sessionPaths(cwd, sourceId).attachments, target.attachments, {
    recursive: true,
    force: true,
  }).catch((error: unknown) => {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw errorOf(error);
  });
  await atomicWrite(
    target.events,
    `${lines.map((line) => JSON.stringify(line)).join("\n")}\n`,
    0o600,
  );
  await cp(sessionPaths(cwd, sourceId).logs, target.logs, {
    recursive: true,
    force: true,
  }).catch((error: unknown) => {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw errorOf(error);
  });
  const lastPage = selected.reduce(
    (latest, { event }) =>
      event.type === "context.compacted"
        ? Math.max(latest, event.page ?? event.contextSummary?.page ?? 0)
        : latest,
    0,
  );
  await copyPageArchive(sourcePaths, target, lastPage);
  const workerPage = selected.reduce((latest, { event }) => {
    if (event.type !== "worker.event" || event.event.type !== "context.compacted") return latest;
    return Math.max(latest, event.event.page ?? event.event.contextSummary?.page ?? 0);
  }, 0);
  if (workerPage > 0) {
    const sourceWorker = sessionPaths(cwd, `${sourceId}_worker`);
    const targetWorker = sessionPaths(cwd, `${id}_worker`);
    await copyPageArchive(sourceWorker, targetWorker, workerPage);
    await cp(sourceWorker.logs, targetWorker.logs, { recursive: true, force: true }).catch(
      (error: unknown) => {
        if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw errorOf(error);
      },
    );
  }

  const now = new Date().toISOString();
  const requestedTitle = options.title ? redact(options.title.trim()).slice(0, 72) : "";
  const title = requestedTitle || `${source.title} (fork)`.slice(0, 72);
  const record: SessionSummary = {
    id,
    title,
    project: source.project || basename(cwd),
    createdAt: now,
    updatedAt: now,
    stopReason: "end",
    messageCount,
    lastPrompt: source.lastPrompt,
  };
  await serialized(cwd, async () => {
    const sessions = (await loadForWrite(cwd)).filter((session) => session.id !== id);
    sessions.push(record);
    await writeIndexFile(cwd, sessions);
  });
  return record;
}
