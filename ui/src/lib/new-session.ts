import { i18n, t } from "./i18n.svelte";
import { placeKey } from "./place";
import type { RunStore } from "./run.svelte";
import type { IconName, Project, TaskStatusKind } from "./types";

export interface NewSessionProject {
  id: string;
  name: string;
  path?: string;
  /** Where the folder lives: absent for this computer, else `server` or a computer id. */
  location?: string;
  lastOpenedAt?: string;
}

export interface NewSessionTask {
  id: string;
  title: string;
  project: string;
  status: TaskStatusKind;
  updatedAt: string;
  messageCount?: number;
  tokens?: number;
}

export const RECENT_STATUS: Record<
  TaskStatusKind,
  { label: string; icon: IconName; needsAttention: boolean }
> = {
  working: {
    get label() {
      return t("In progress");
    },
    icon: "refresh",
    needsAttention: false,
  },
  waiting: {
    get label() {
      return t("Awaiting a decision");
    },
    icon: "tasks",
    needsAttention: true,
  },
  review: {
    get label() {
      return t("In review");
    },
    icon: "search",
    needsAttention: true,
  },
  done: {
    get label() {
      return t("Done");
    },
    icon: "check",
    needsAttention: false,
  },
  error: {
    get label() {
      return t("Error");
    },
    icon: "x",
    needsAttention: true,
  },
  interrupted: {
    get label() {
      return t("Interrupted");
    },
    icon: "stop",
    needsAttention: true,
  },
  stopped: {
    get label() {
      return t("Stopped");
    },
    icon: "stop",
    needsAttention: false,
  },
};

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
export const RECENT_PROJECTS_WINDOW_DAYS = 30;
const RECENT_PROJECTS_WINDOW_MS = RECENT_PROJECTS_WINDOW_DAYS * DAY;

function projectOpenedAt(project: NewSessionProject): number {
  if (!project.lastOpenedAt) return Number.NEGATIVE_INFINITY;
  const time = Date.parse(project.lastOpenedAt);
  return Number.isFinite(time) ? time : Number.NEGATIVE_INFINITY;
}

export function latestTaskUpdatedAt(
  tasks?: ReadonlyArray<{ updatedAt?: string }>,
): string | undefined {
  if (!tasks?.length) return undefined;
  let latestTime = Number.NEGATIVE_INFINITY;
  let latestValue: string | undefined;
  for (const task of tasks) {
    if (!task.updatedAt) continue;
    const time = Date.parse(task.updatedAt);
    if (Number.isFinite(time) && time > latestTime) {
      latestTime = time;
      latestValue = task.updatedAt;
    }
  }
  return latestValue;
}

export function filterRecentProjects(
  projects: readonly NewSessionProject[],
  currentId: string | null = null,
  now: Date = new Date(),
): NewSessionProject[] {
  const cutoff = now.getTime() - RECENT_PROJECTS_WINDOW_MS;
  const visible = projects.filter((project) => {
    if (currentId !== null && project.id === currentId) return true;
    return projectOpenedAt(project) >= cutoff;
  });

  return [...visible].sort((left, right) => {
    const leftCurrent = currentId !== null && left.id === currentId;
    const rightCurrent = currentId !== null && right.id === currentId;
    if (leftCurrent !== rightCurrent) return leftCurrent ? -1 : 1;
    const leftTime = projectOpenedAt(left);
    const rightTime = projectOpenedAt(right);
    if (leftTime === rightTime) return left.name.localeCompare(right.name);
    return leftTime < rightTime ? 1 : -1;
  });
}

export function recentSessionProjects(
  projects: readonly Project[],
  currentId: string | null = null,
  now: Date = new Date(),
): NewSessionProject[] {
  const mapped: NewSessionProject[] = [];
  for (const entry of projects) {
    if (entry.projectRoot === null) continue;
    const lastOpenedAt = entry.lastOpenedAt ?? latestTaskUpdatedAt(entry.tasks);
    mapped.push({
      id: entry.path ? placeKey(entry.path, entry.location) : entry.id,
      name: entry.name,
      ...(entry.path ? { path: entry.path } : {}),
      ...(entry.location ? { location: entry.location } : {}),
      ...(lastOpenedAt ? { lastOpenedAt } : {}),
    });
  }
  return filterRecentProjects(mapped, currentId, now);
}
const dates = new Map<string, Intl.DateTimeFormat>();
/** Building a formatter is slow, and the task list formats one date per row on every change. */
export function dateFormat(options: Intl.DateTimeFormatOptions): Intl.DateTimeFormat {
  const key = `${i18n.locale} ${JSON.stringify(options)}`;
  let format = dates.get(key);
  if (!format) {
    format = new Intl.DateTimeFormat(i18n.locale, options);
    dates.set(key, format);
  }
  return format;
}

export function taskAge(iso: string, now: Date = new Date()): string {
  const time = Date.parse(iso);
  if (!Number.isFinite(time)) return "";

  const delta = now.getTime() - time;
  if (delta < MINUTE) return t("now");
  if (delta < HOUR) return t("{0} min", [Math.floor(delta / MINUTE)]);
  if (delta < DAY) return t("{0} hr", [Math.floor(delta / HOUR)]);
  if (delta < 7 * DAY) return t("{0} d", [Math.floor(delta / DAY)]);

  const date = new Date(time);
  return dateFormat({
    day: "numeric",
    month: "short",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "numeric" as const }),
  }).format(date);
}

function updatedAt(task: NewSessionTask): number {
  const time = Date.parse(task.updatedAt);
  return Number.isFinite(time) ? time : Number.NEGATIVE_INFINITY;
}

export function filterRecent(
  tasks: readonly NewSessionTask[],
  query = "",
  limit = 6,
): NewSessionTask[] {
  const needle = query.trim().toLowerCase();
  const filtered = tasks.filter((task) => {
    if (!needle) return true;
    return task.title.toLowerCase().includes(needle) || task.project.toLowerCase().includes(needle);
  });

  const sorted = [...filtered].sort((left, right) => {
    const leftTime = updatedAt(left);
    const rightTime = updatedAt(right);
    if (leftTime === rightTime) return 0;
    return leftTime < rightTime ? 1 : -1;
  });

  return sorted.slice(0, Math.max(0, Math.floor(limit)));
}

export function recentTasks(run: RunStore): NewSessionTask[] {
  return run.sessions.map((session) => ({
    id: session.id,
    title: session.title,
    project: run.project,
    status: run.statusOf(session),
    updatedAt: session.updatedAt,
    ...(session.messageCount === undefined ? {} : { messageCount: session.messageCount }),
    ...(session.tokens === undefined ? {} : { tokens: session.tokens }),
  }));
}
