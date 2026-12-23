import { readdir, stat } from "node:fs/promises";
import { basename, join } from "node:path";
import type { SessionAttention, SessionSummary } from "../../core/services/storage";
import type { Event } from "../../core/types";
import { redact } from "../../util/redact";
import { projectPaths, sessionPaths } from "../paths";
import { projectBranches } from "./branches";
import { readTolerant } from "./envelope";
import { movedSummary, sortSessions } from "./summary-index";

export function isValidSessionId(id: string): boolean {
  return /^[\w-]+$/.test(id);
}

function sessionsRoot(cwd: string): string {
  return join(projectPaths(cwd).flecten, "sessions");
}

export function titleFromPrompt(prompt: string, id: string): string {
  const first = redact(prompt).split("\n")[0]?.trim() ?? "";
  return first.slice(0, 72) || id;
}

export function applyLifecycle(
  summary: Pick<SessionSummary, "running" | "interrupted" | "stopReason">,
  event: Event,
): void {
  switch (event.type) {
    case "session.started":
      summary.running = true;
      delete summary.interrupted;
      delete summary.stopReason;
      break;
    case "run.interrupted":
      summary.running = false;
      summary.interrupted = true;
      break;
    case "session.finished":
      summary.running = false;
      delete summary.interrupted;
      summary.stopReason = event.result.stopReason;
      break;
  }
}

/** Events come from disk unchecked beyond their type, hence the optional reads. */
export function applyAttention(attention: SessionAttention, event: Event): void {
  if (event.type === "session.started") {
    if (!event.internal) delete attention.acceptance;
  } else if (event.type === "worker.acceptance") {
    const phase = event.acceptance?.phase;
    if (phase === "accepted" || phase === "stopped") attention.acceptance = phase;
    else delete attention.acceptance;
  } else if (event.type === "session.state") {
    attention.waiting = Boolean(event.state?.approvals?.length || event.state?.questions?.length);
  }
}

export async function listSessionIds(cwd: string): Promise<string[]> {
  const entries = await readdir(sessionsRoot(cwd), { withFileTypes: true }).catch(
    (error: unknown) => {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
      throw error;
    },
  );
  return entries
    .filter((entry) => entry.isDirectory() && isValidSessionId(entry.name))
    .map((entry) => entry.name);
}

export async function scanSession(cwd: string, id: string): Promise<SessionSummary | undefined> {
  try {
    const paths = sessionPaths(cwd, id);
    const [read, meta] = await Promise.all([readTolerant(paths.events), stat(paths.events)]);
    const activeEnvelopes = projectBranches(read.envelopes).envelopes;
    const started = activeEnvelopes.find((envelope) => envelope.event.type === "session.started");
    if (started?.event.type !== "session.started") return undefined;

    let title = titleFromPrompt(started.event.prompt, id);
    let customTitle = false;
    let lastPrompt = redact(started.event.prompt);
    let messageCount = 0;
    let tokens = 0;
    const lifecycle: Pick<SessionSummary, "running" | "interrupted" | "stopReason"> = {};
    const attention: SessionAttention = { waiting: false };
    for (const envelope of activeEnvelopes) {
      applyLifecycle(lifecycle, envelope.event);
      applyAttention(attention, envelope.event);
      switch (envelope.event.type) {
        case "session.started":
          if (!envelope.event.internal && !envelope.event.resumed && !envelope.event.continuation)
            lastPrompt = redact(envelope.event.prompt);
          break;
        case "session.titled": {
          const clean = redact(envelope.event.title.trim()).slice(0, 72);
          if (clean && (envelope.event.source === "user" || !customTitle)) {
            title = clean;
            if (envelope.event.source === "user") customTitle = true;
          }
          break;
        }
        case "message.finished":
          messageCount += 1;
          break;
        case "session.finished":
          tokens += envelope.event.result.usage.input + envelope.event.result.usage.output;
          break;
      }
    }

    const createdAt =
      started.schemaVersion > 0
        ? started.ts
        : (meta.birthtimeMs > 0 ? meta.birthtime : meta.mtime).toISOString();
    const moved = await movedSummary(cwd, id);
    return {
      id,
      title,
      ...(moved ? { moved } : {}),
      ...(customTitle ? { customTitle: true } : {}),
      project: basename(cwd),
      createdAt,
      updatedAt: meta.mtime.toISOString(),
      ...lifecycle,
      messageCount,
      tokens,
      lastPrompt,
      ...(started.event.startedBy ? { startedBy: started.event.startedBy } : {}),
      attention,
    };
  } catch {
    return undefined;
  }
}

export async function scanSessions(cwd: string): Promise<SessionSummary[]> {
  const ids = await listSessionIds(cwd);
  const sessions = await Promise.all(ids.map((id) => scanSession(cwd, id)));
  return sortSessions(
    sessions.filter((session): session is SessionSummary => session !== undefined),
  );
}
