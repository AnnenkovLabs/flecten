import type { InlineImage } from "../../../../shared/inline-images";
import { t } from "../i18n.svelte";
import { eventMessageImages, messageImagesFromInline, promptTitle } from "../message-images";
import type { MessageImage } from "../message-types";
import type {
  AgentEvent,
  AgentRunResult,
  AgentSessionSummary,
  Project,
  TaskStatusKind,
} from "../types";
import { relativeTime } from "../ui-polish";

export function projectTasks(
  sessions: readonly AgentSessionSummary[],
  name: string,
  status: (session: AgentSessionSummary) => TaskStatusKind,
): Project[] {
  const tasks = sessions.map((session) => ({
    id: session.id,
    title: session.title,
    ...(session.origin === "lines" && session.lineId ? { lineId: session.lineId } : {}),
    status: status(session),
    age: relativeTime(session.updatedAt),
    updatedAt: session.updatedAt,
    ...(session.lastPrompt === undefined ? {} : { lastPrompt: session.lastPrompt }),
    ...(session.messageCount === undefined ? {} : { messageCount: session.messageCount }),
    ...(session.startedBy ? { startedBy: session.startedBy } : {}),
  }));
  return [{ id: "current", name, age: "", current: true, tasks }];
}

/** The task list as runs start and finish, before the next sessions.list catches up. */

function firstLine(text: string): string {
  return text.split("\n")[0]?.slice(0, 72) ?? "";
}

function byRecent(list: AgentSessionSummary[]): AgentSessionSummary[] {
  return list.sort((left, right) => right.updatedAt.localeCompare(left.updatedAt));
}

export function startedSessions(
  list: readonly AgentSessionSummary[],
  id: string,
  prompt: string,
  images?: readonly MessageImage[],
): AgentSessionSummary[] {
  const existing = list.find((session) => session.id === id);
  const { stopReason: _stopReason, ...rest } = existing ?? {};
  const summary: AgentSessionSummary = {
    ...rest,
    id,
    title: existing?.title || promptTitle(prompt, images) || firstLine(prompt) || id,
    updatedAt: new Date().toISOString(),
  };
  return [summary, ...list.filter((session) => session.id !== id)];
}

export function startedInlineSessions(
  list: readonly AgentSessionSummary[],
  id: string,
  prompt: string,
  inlineImages?: readonly InlineImage[],
): AgentSessionSummary[] {
  return startedSessions(
    list,
    id,
    prompt,
    prompt ? messageImagesFromInline(prompt, inlineImages) : undefined,
  );
}

function startedEventSessions(
  list: readonly AgentSessionSummary[],
  event: Extract<AgentEvent, { type: "session.started" }>,
): AgentSessionSummary[] {
  const userStart = !event.resumed && !event.continuation;
  const next = startedSessions(
    list,
    event.sessionId,
    userStart ? (event.prompt ?? "") : "",
    userStart ? eventMessageImages(event) : undefined,
  );
  const { startedBy } = event;
  return startedBy
    ? next.map((session) => (session.id === event.sessionId ? { ...session, startedBy } : session))
    : next;
}

export function finishedSessions(
  list: readonly AgentSessionSummary[],
  id: string,
  stopReason: AgentRunResult["stopReason"],
): AgentSessionSummary[] {
  const existing = list.find((session) => session.id === id);
  const summary: AgentSessionSummary = {
    ...(existing ?? { title: id }),
    id,
    updatedAt: new Date().toISOString(),
    stopReason,
  };
  return existing
    ? list.map((session) => (session.id === id ? summary : session))
    : [summary, ...list];
}

/** Sessions from the core, keeping local entries the core does not list yet. */
export function mergedSessions(
  current: readonly AgentSessionSummary[],
  fetched: readonly AgentSessionSummary[],
): AgentSessionSummary[] {
  const merged = new Map(current.map((session) => [session.id, session]));
  // A chat without a move mark no longer has one.
  for (const session of fetched) {
    const { moved: _old, ...before } = merged.get(session.id) ?? session;
    merged.set(session.id, { ...before, ...session });
  }
  return byRecent([...merged.values()]);
}

export function sortedSessions(list: readonly AgentSessionSummary[]): AgentSessionSummary[] {
  return byRecent([...list]);
}

function titledSessions(
  list: readonly AgentSessionSummary[],
  id: string,
  title: string,
): AgentSessionSummary[] {
  return list.map((session) => (session.id === id ? { ...session, title } : session));
}

export function finishedLabel(stopReason: AgentRunResult["stopReason"]): string {
  switch (stopReason) {
    case "done":
    case "end":
      return t("done");
    case "stopped":
      return t("stopped");
    case "budget":
      return t("stopped at the budget limit");
    case "max_turns":
      return t("turn limit reached");
    case "error":
      return t("error");
  }
}

/** The task list after an event of any session. */
export function sessionsAfter(
  list: AgentSessionSummary[],
  event: AgentEvent,
): AgentSessionSummary[] {
  if (event.type === "session.started" && !event.internal) return startedEventSessions(list, event);
  if (event.type === "session.finished")
    return finishedSessions(list, event.sessionId, event.result.stopReason);
  if (event.type === "session.titled") return titledSessions(list, event.sessionId, event.title);
  return list;
}

/** Events after which the versions of the user's messages may differ. */
export function refreshesVersions(event: AgentEvent): boolean {
  if (event.type === "session.started")
    return !event.internal && !event.resumed && !event.continuation;
  return event.type === "steer.applied" || event.type === "session.finished";
}
