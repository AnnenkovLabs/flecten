import type { AtlasUnfinished } from "../../shared/atlas";
import type { SessionAttention, SessionSummary } from "../core/services/storage";
import type { Event } from "../core/types";
import { SandboxManager } from "../sandbox/manager";
import { applyAttention, backfillAttention } from "../store/events/index";
import { abortable } from "../util/abort";
import type { AppService } from "./service-types";

function details(events: Event[]) {
  let next = "";
  let last = "";
  const attention: SessionAttention = { waiting: false };
  for (const source of events) {
    const event = source.type === "worker.event" ? source.event : source;
    if (event.type === "context.compacted" && event.contextSummary)
      next = event.contextSummary.fields.next;
    if (event.type === "message.finished") last = event.text;
    applyAttention(attention, source);
  }
  return {
    where: (next || last).split("\n")[0]?.trimEnd().slice(0, 300) ?? "",
    attention,
  };
}

function stateOf(
  session: SessionSummary,
  task: ReturnType<AppService["session"]["activity"]>[number] | undefined,
  { waiting, acceptance }: SessionAttention,
) {
  const pending = task ? task.approvals || task.state?.questions?.length : waiting;
  if (pending) return "waiting";
  if (task?.running) return "running";
  if (session.interrupted) return "interrupted";
  if (session.running) return "running";
  if (acceptance === "accepted") return undefined;
  if (acceptance === "stopped" || session.stopReason === "stopped") return "stopped";
  return undefined;
}

export async function unfinished(app: AppService, signal: AbortSignal) {
  const { projectRoot: project, cwd } = app.info();
  if (!project) return [];
  const items: AtlasUnfinished[] = [];
  const sandboxes = (await abortable(new SandboxManager({ project }).list(), signal)).filter(
    (box) => !box.applied && box.status?.commits,
  );
  const owned = new Set(sandboxes.map((box) => box.owner.sessionId));
  const live = new Map(app.session.activity().map((task) => [task.sessionId, task]));
  await abortable(backfillAttention(cwd, signal), signal);
  const sessions = await abortable(app.listSessions(), signal);
  const owners = new Map<string, Omit<AtlasUnfinished, "state">>();
  for (const session of sessions) {
    signal.throwIfAborted();
    const task = live.get(session.id);
    // The index already says whether a chat can be listed: only those journals are read.
    if (session.attention && !stateOf(session, task, session.attention) && !owned.has(session.id))
      continue;
    const { where, attention } = details(await abortable(app.readSession(session.id), signal));
    const state = stateOf(session, task, attention);
    const info = {
      sessionId: session.id,
      title: session.title,
      updatedAt: session.updatedAt,
      where,
    };
    if (state) items.push({ ...info, state });
    owners.set(session.id, info);
  }
  for (const box of sandboxes) {
    const sessionId = box.owner.sessionId ?? "";
    const info = owners.get(sessionId) ?? {
      sessionId,
      title: box.owner.label,
      where: box.branch,
      updatedAt: new Date(box.createdAt).toISOString(),
    };
    items.push({ ...info, state: "unapplied", sandboxId: box.id });
  }
  return items;
}
