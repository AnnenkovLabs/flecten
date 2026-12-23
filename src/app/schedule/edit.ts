import type { ScheduleEntry, ScheduleSave, ScheduleView } from "../../../shared/schedule";
import { describeCron, nextCron, parseCron } from "./cron";

const MAX_ENTRIES = 100;

export function cronAfter(expression: string, after: number): string {
  const next = nextCron(parseCron(expression), after);
  if (next === undefined) throw new Error(`cron "${expression}" never happens.`);
  return new Date(next).toISOString();
}

export function viewOf(entry: ScheduleEntry): ScheduleView {
  return {
    ...entry,
    when: entry.cron
      ? describeCron(entry.cron)
      : { kind: "once", at: entry.at ?? (entry.nextRun as string) },
  };
}

function created(input: ScheduleSave, now: number): ScheduleEntry {
  const { title, prompt, sessionId, cron, at } = input;
  if (!title || !prompt || !sessionId) throw new Error("title, prompt and sessionId are required.");
  if (!cron === !at) throw new Error("Give either cron or at.");
  if (at && Date.parse(at) <= now) throw new Error("at is in the past. Give a later time.");
  return {
    id: `sch_${crypto.randomUUID().slice(0, 8)}`,
    title,
    prompt,
    chat: sessionId,
    newChat: input.newChat ?? false,
    wake: input.wake ?? false,
    ...(cron ? { cron } : {}),
    ...(at ? { at: new Date(at).toISOString() } : {}),
    ...(input.model ? { model: input.model } : {}),
    enabled: input.enabled ?? true,
    failures: 0,
    nextRun: cron ? cronAfter(cron, now) : new Date(at as string).toISOString(),
  };
}

function changed(entry: ScheduleEntry, input: ScheduleSave, now: number): ScheduleEntry {
  if (input.cron && input.at) throw new Error("Give either cron or at.");
  if (input.at && Date.parse(input.at) <= now)
    throw new Error("at is in the past. Give a later time.");
  const next: ScheduleEntry = { ...entry };
  if (input.title) next.title = input.title;
  if (input.prompt) next.prompt = input.prompt;
  if (input.model) next.model = input.model;
  if (input.newChat !== undefined) next.newChat = input.newChat;
  const resumed = input.enabled === true && !entry.enabled;
  if (input.enabled !== undefined) next.enabled = input.enabled;
  if (input.cron) {
    next.cron = input.cron;
    delete next.at;
  }
  if (input.at) {
    next.at = new Date(input.at).toISOString();
    delete next.cron;
  }
  if (input.cron || input.at || resumed) {
    next.failures = 0;
    delete next.paused;
    // Resuming a one-time entry that was missed runs it right away.
    next.nextRun = next.cron
      ? cronAfter(next.cron, now)
      : new Date(Math.max(Date.parse(next.at as string), now)).toISOString();
  }
  return next;
}

/** The list after `schedules.save`, and the entry that was saved. */
export function saved(entries: ScheduleEntry[], input: ScheduleSave, now: number) {
  if (input.id) {
    const current = entries.find((entry) => entry.id === input.id);
    if (!current) throw new Error(`Unknown schedule: ${input.id}. Use schedule_list.`);
    const entry = changed(current, input, now);
    return { entry, entries: entries.map((item) => (item === current ? entry : item)) };
  }
  const entry = created(input, now);
  // A chat waits for one thing at a time: a new wake-up replaces the old one.
  const kept = entry.wake
    ? entries.filter((item) => !item.wake || item.chat !== entry.chat)
    : entries;
  if (kept.length >= MAX_ENTRIES) throw new Error("Too many schedules. Delete some first.");
  return { entry, entries: [...kept, entry] };
}

const MAX_FAILURES = 3;

function paused(entry: ScheduleEntry, detail: string): ScheduleEntry {
  return { ...entry, enabled: false, paused: { reason: "failures", detail } };
}

/** More than a week late: a repeating entry moves on, a one-time entry waits for the user. */
export function missed(entry: ScheduleEntry, now: number): ScheduleEntry {
  if (entry.cron) return { ...entry, nextRun: cronAfter(entry.cron, now) };
  const { nextRun: _, ...rest } = entry;
  return { ...rest, enabled: false, paused: { reason: "missed" } };
}

export function started(entry: ScheduleEntry, chat: string, now: number): ScheduleEntry {
  const { nextRun, ...rest } = entry;
  // A run asked for early leaves the planned time in place.
  const next = entry.cron
    ? nextRun && Date.parse(nextRun) > now
      ? nextRun
      : cronAfter(entry.cron, now)
    : undefined;
  return {
    ...rest,
    lastRun: { at: new Date(now).toISOString(), chat, outcome: "running" },
    ...(next ? { nextRun: next } : {}),
  };
}

/** The entry after its run, or nothing for a one-time entry that ran. */
export function finished(
  entry: ScheduleEntry,
  outcome: "done" | "failed" | "stopped",
  detail: string,
): ScheduleEntry | undefined {
  if (!entry.lastRun) return entry;
  // Unless it got a new time meanwhile, a one-time entry is over.
  if (entry.at && !entry.nextRun) return undefined;
  const failures =
    outcome === "failed" ? entry.failures + 1 : outcome === "done" ? 0 : entry.failures;
  const next = { ...entry, lastRun: { ...entry.lastRun, outcome }, failures };
  return failures >= MAX_FAILURES ? paused(next, detail) : next;
}

export function notStarted(entry: ScheduleEntry, detail: string): ScheduleEntry {
  const next = { ...entry, failures: entry.failures + 1 };
  return next.failures >= MAX_FAILURES ? paused(next, detail) : next;
}
