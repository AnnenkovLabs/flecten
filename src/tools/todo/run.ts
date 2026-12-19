import type { ToolResult } from "../../core/types";
import type { ToolContext } from "../types";
import { defineTool } from "../types";
import { type TodoArgs, type TodoItem, todoSpec } from "./schema";

export interface TodoStats {
  total: number;
  completed: number;
  inProgress: number;
  pending: number;
  cancelled: number;
}

const MARK: Record<TodoItem["status"], string> = {
  completed: "x",
  in_progress: "~",
  pending: " ",
  cancelled: "-",
};

function normalizeItems(raw: readonly TodoItem[]): { items: TodoItem[]; demoted: number } {
  let activeSeen = false;
  let demoted = 0;
  const items = raw.map((item) => {
    const content = item.content.trim();
    if (item.status === "in_progress") {
      if (!activeSeen) {
        activeSeen = true;
        return { content, status: "in_progress" as const };
      }
      demoted += 1;
      return { content, status: "pending" as const };
    }
    return { content, status: item.status };
  });
  return { items, demoted };
}

function countStats(items: readonly TodoItem[]): TodoStats {
  const stats: TodoStats = {
    total: items.length,
    completed: 0,
    inProgress: 0,
    pending: 0,
    cancelled: 0,
  };
  for (const item of items) {
    if (item.status === "completed") stats.completed += 1;
    else if (item.status === "in_progress") stats.inProgress += 1;
    else if (item.status === "cancelled") stats.cancelled += 1;
    else stats.pending += 1;
  }
  return stats;
}

export async function runTodo(args: TodoArgs, context?: ToolContext): Promise<ToolResult> {
  const kept = context?.omittedTodos?.(args.items) ?? [];
  const { items, demoted } = normalizeItems([
    ...args.items,
    ...kept.map((content) => ({ content, status: "pending" as const })),
  ]);
  const stats = countStats(items);

  if (items.length === 0) {
    return {
      ok: true,
      output: "Checklist cleared.",
      data: { kind: "todo", items: [], stats },
    };
  }

  const active = items.find((item) => item.status === "in_progress");
  const summaryParts = [`${stats.completed}/${stats.total} completed`];
  if (stats.inProgress > 0) summaryParts.push(`${stats.inProgress} in progress`);
  if (stats.pending > 0) summaryParts.push(`${stats.pending} pending`);
  if (stats.cancelled > 0) summaryParts.push(`${stats.cancelled} cancelled`);

  const header = `Checklist updated (${summaryParts.join(", ")}).${active ? ` Active: ${active.content}` : ""}`;
  const lines = items.map((item, index) => `${index + 1}. [${MARK[item.status]}] ${item.content}`);
  const notice = [
    demoted > 0
      ? `Only one task can be in_progress at a time; demoted ${demoted} extra item(s) to pending.`
      : "",
    kept.length > 0
      ? `Kept ${kept.length} unfinished item(s) missing from this update. To close an item, send it as completed or cancelled.`
      : "",
  ]
    .filter(Boolean)
    .join("\n");

  return {
    ok: true,
    output: [header, ...lines].join("\n"),
    ...(notice ? { notice } : {}),
    data: { kind: "todo", items, stats },
  };
}

export const todoTool = defineTool({
  ...todoSpec,
  mutating: false,
  execute: runTodo,
});
