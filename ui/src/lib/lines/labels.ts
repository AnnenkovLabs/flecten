import type { LinesJournalEntry, LinesTask, LinesWhen } from "../../../../shared/lines";
import { i18n, t } from "../i18n.svelte";
import { server } from "../server/store.svelte";

export const taskStates = {
  queued: "Queued",
  running: "Running",
  waiting_approval: "Waiting for you",
  waiting_answer: "Waiting for you",
  finished: "Finished",
  failed: "Failed",
  interrupted: "Stopped",
  stopped: "Stopped",
} as const;
/** A task of an offline computer waits for that computer, whatever its own state says. */
export function taskLabel(task: LinesTask) {
  const waiting =
    task.state === "queued" || task.state === "running"
      ? server.waitingFor(task.project)
      : undefined;
  return waiting ? t("Waiting for {0}", [waiting]) : t(taskStates[task.state]);
}
export const activity = {
  idle: "Idle",
  thinking: "Thinking",
  working: "Working",
  waiting: "Waiting for you",
  blocked: "Blocked",
} as const;
export const decisions = {
  woke: "Woke",
  spoke: "Spoke",
  silent: "Stayed quiet",
  held: "Held until you're back",
  skipped: "Skipped",
  failed: "Failed",
} as const;
export const results = {
  reported: "Reported",
  silent: "Quiet",
  skipped: "Skipped",
  failed: "Failed",
} as const;
export const days = [1, 2, 3, 4, 5, 6, 0];
export function weekday(day: number) {
  return new Date(2026, 0, 4 + day).toLocaleDateString(i18n.locale, { weekday: "short" });
}
export function dayGroup(list: number[]) {
  if (list.length === 5 && list.every((d) => d > 0 && d < 6)) return t("Weekdays");
  if (list.length === 2 && list.includes(0) && list.includes(6)) return t("Weekends");
  if (list.length === 7) return t("Daily");
  return list.map((day) => weekday(day)).join(", ");
}
export function money(amount: number) {
  return amount.toLocaleString(i18n.locale, { style: "currency", currency: "USD" });
}
export function time(at: string) {
  return new Date(at).toLocaleTimeString(i18n.locale, {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  });
}
export function date(at: string) {
  return new Date(at).toLocaleString(i18n.locale, { dateStyle: "medium", timeStyle: "short" });
}
export function due(at: string) {
  const day = at.length === 10 ? new Date(`${at}T00:00:00`) : new Date(at);
  return t("Due {0}", [
    day.toLocaleDateString(i18n.locale === "en" ? "en-GB" : i18n.locale, {
      weekday: "long",
      day: "numeric",
      month: "long",
    }),
  ]);
}
export function events(extra: string[]) {
  return [
    { value: "task.finished", label: t("When a task finishes") },
    { value: "task.failed", label: t("When a task fails") },
    { value: "incident", label: t("On an incident") },
    ...extra.map((value) => ({ value, label: value })),
  ];
}
export function schedule(when: LinesWhen) {
  if ("event" in when) return events([]).find((e) => e.value === when.event)?.label ?? when.event;
  if ("daily" in when)
    return t("{0} at {1}", [
      dayGroup(when.daily.days),
      when.daily.time === "rest_end" ? t("End of rest") : when.daily.time,
    ]);
  const { minutes } = when.every;
  if (minutes % 60) return t("Every {0} minutes", [minutes]);
  return minutes === 60 ? t("Every hour") : t("Every {0} hours", [minutes / 60]);
}
export function source(entry: LinesJournalEntry) {
  switch (entry.kind) {
    case "task":
      return t("Task finished in {0}", [entry.source]);
    case "watch":
      return t("Watch: {0}", [entry.source]);
    case "digest":
      return t("Digest");
    case "thread":
      return t("Checking on a thread");
    case "github":
      return t("GitHub: {0}", [entry.source]);
    default:
      return entry.source;
  }
}
export function linkedTask(tasks: LinesTask[], link: Pick<LinesTask, "project" | "sessionId">) {
  return tasks.find((task) => task.sessionId === link.sessionId && task.project === link.project);
}
