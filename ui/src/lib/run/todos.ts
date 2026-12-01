import type { ThreadItem } from "../types";

export type TodoStatus = "pending" | "in_progress" | "completed" | "cancelled";

export interface TodoEntry {
  content: string;
  status: TodoStatus;
}

export interface TodoProgress {
  total: number;
  completed: number;
  inProgress: number;
  pending: number;
  cancelled: number;
  active?: TodoEntry | undefined;
  next?: TodoEntry | undefined;
  allDone: boolean;
}

const VALID_STATUSES = new Set<string>(["pending", "in_progress", "completed", "cancelled"]);

export function extractTodoEntries(data: unknown): TodoEntry[] | undefined {
  if (typeof data !== "object" || data === null) return undefined;
  const record = data as Record<string, unknown>;
  if (record.kind !== "todo") return undefined;
  const raw = Array.isArray(record.items)
    ? record.items
    : Array.isArray(record.todos)
      ? record.todos
      : undefined;
  if (!raw) return undefined;
  const entries: TodoEntry[] = [];
  for (const item of raw) {
    if (typeof item !== "object" || item === null) continue;
    const entry = item as Record<string, unknown>;
    if (typeof entry.content !== "string" || entry.content.trim().length === 0) continue;
    const status: TodoStatus =
      typeof entry.status === "string" && VALID_STATUSES.has(entry.status)
        ? (entry.status as TodoStatus)
        : "pending";
    entries.push({ content: entry.content.trim(), status });
  }
  return entries;
}

/** Derives the latest active checklist from the thread's completed `todo` tool calls. */
export function latestTodosFromThread(items: readonly ThreadItem[]): TodoEntry[] {
  for (let i = items.length - 1; i >= 0; i -= 1) {
    const item = items[i];
    if (item?.kind !== "run") continue;
    const actions = item.summary.list;
    for (let j = actions.length - 1; j >= 0; j -= 1) {
      const action = actions[j];
      if (action?.tool !== "todo" || action.failed || action.running) continue;
      const parsed = extractTodoEntries(action.detail?.resultData);
      if (parsed !== undefined) return parsed;
    }
  }
  return [];
}

export function todoProgress(entries: readonly TodoEntry[]): TodoProgress {
  let completed = 0;
  let inProgress = 0;
  let pending = 0;
  let cancelled = 0;
  let active: TodoEntry | undefined;
  let next: TodoEntry | undefined;
  for (const entry of entries) {
    if (entry.status === "completed") completed += 1;
    else if (entry.status === "in_progress") {
      inProgress += 1;
      active ??= entry;
    } else if (entry.status === "cancelled") cancelled += 1;
    else {
      pending += 1;
      next ??= entry;
    }
  }
  const total = entries.length;
  return {
    total,
    completed,
    inProgress,
    pending,
    cancelled,
    active,
    next,
    allDone: total > 0 && pending === 0 && inProgress === 0,
  };
}
