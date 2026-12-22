import type { AgentEvent } from "../agent-protocol";
import { nextId } from "../run-helpers";
import type { CompactionItem, ThreadItem } from "../types";

export type CompactionEvent = Extract<
  AgentEvent,
  { type: "context.compaction" | "context.compacted" }
>;

const isOpen = (item: CompactionItem) => item.state === "scheduled" || item.state === "running";

function openRow(
  items: readonly ThreadItem[],
  owner: "worker" | undefined,
  id: string | undefined,
): CompactionItem | undefined {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    if (item?.kind !== "compaction" || item.owner !== owner || !isOpen(item)) continue;
    // Logs from before compaction had ids end the latest open row.
    if (!id || item.compactionId === id) return item;
  }
}

/**
 * One compaction is one row that changes state where it stands. A scheduled row moves once,
 * to the place where it actually happens. `placed` means the row took the end of the thread,
 * so the activity above it is finished.
 */
export function applyCompaction(
  items: ThreadItem[],
  event: CompactionEvent,
  owner?: "worker",
  timestamp = Date.now(),
): { row: CompactionItem; placed: boolean } {
  const found = openRow(items, owner, event.id);
  const base: CompactionItem = found ?? {
    kind: "compaction",
    id: nextId("compaction"),
    compactionId: event.id ?? "",
    state: "done",
    trigger: event.trigger ?? "automatic",
    ...(owner ? { owner } : {}),
  };
  let row = base;
  let placed = false;
  if (!found) {
    items.push(base);
    row = items[items.length - 1] as CompactionItem;
    placed = true;
  }
  if (event.focus) row.focus = event.focus;
  if (event.type === "context.compacted") {
    row.state = "done";
    row.summary = event.displaySummary ?? event.summary;
    if (event.before !== undefined) row.before = event.before;
    if (event.after !== undefined) row.after = event.after;
    if (event.fallback) row.fallback = true;
    return { row, placed };
  }
  if (event.status === "started") {
    if (found?.state === "scheduled") {
      items.splice(items.indexOf(found), 1);
      items.push(found);
      placed = true;
    }
    row.state = "running";
    row.startedAt = timestamp;
  } else if (event.status === "scheduled") {
    row.state = "scheduled";
    return { row, placed: false };
  } else {
    row.state = event.reason === "interrupted" ? "interrupted" : event.status;
    if (event.reason) row.reason = event.reason;
    if (event.detail) row.detail = event.detail;
  }
  return { row, placed };
}

/**
 * The run or the core ended without telling how a compaction did. A scheduled one survives a
 * finished run, because the core carries it out right after; a lost core forgets it.
 */
export function settleCompactions(
  items: readonly ThreadItem[],
  owner: "worker" | undefined,
  scheduledToo = false,
): void {
  for (const item of items) {
    if (item.kind !== "compaction" || item.owner !== owner) continue;
    if (item.state === "running" || (scheduledToo && item.state === "scheduled"))
      item.state = "interrupted";
  }
}
