import { formatDuration } from "../agent";
import { formatNumber } from "../format";
import { t } from "../i18n.svelte";
import type { RunAction, RunTurn } from "../types";

/** Tools that only look around the project: a streak of them reads as one step. */
const EXPLORE_TOOLS: ReadonlySet<string> = new Set(["read", "grep", "glob", "lsp"]);

/** Shortest streak shown as a group; a single call stays a plain row. */
const MIN_GROUP = 2;

export interface ActionGroup {
  kind: "group";
  /** The first call's id: stable while the streak grows during a live run. */
  id: string;
  label: string;
  duration: string;
  failed: boolean;
  running: boolean;
  actions: RunAction[];
}

export type ActionEntry =
  | { kind: "action"; action: RunAction /** The call above did the same. */; repeat?: boolean }
  | ActionGroup;
export type RunTimelineEntry = { kind: "reasoning"; id: string; turn: RunTurn } | ActionEntry;

function isExplore(action: RunAction): boolean {
  return action.tool !== undefined && EXPLORE_TOOLS.has(action.tool);
}

function isHiddenRoutineAction(action: RunAction): boolean {
  return action.tool === "todo" && !action.failed;
}

function groupLabel(actions: readonly RunAction[]): string {
  const reads = actions.filter((action) => action.tool === "read").length;
  const lsp = actions.filter((action) => action.tool === "lsp").length;
  const searches = actions.length - reads - lsp;
  const parts: string[] = [];
  if (reads > 0) parts.push(t("Files read: {0}", [formatNumber(reads)]));
  if (searches > 0) parts.push(t("Searches: {0}", [formatNumber(searches)]));
  if (lsp > 0) parts.push(t("Symbol checks: {0}", [formatNumber(lsp)]));
  return parts.join(" · ");
}

function groupOf(actions: RunAction[]): ActionGroup {
  const running = actions.some((action) => action.running === true);
  const elapsed = actions.reduce((sum, action) => sum + (action.detail?.durationMs ?? 0), 0);
  return {
    kind: "group",
    id: `group-${actions[0]?.id ?? "empty"}`,
    get label() {
      return groupLabel(actions);
    },
    duration: running ? "…" : elapsed > 0 ? formatDuration(elapsed) : "",
    failed: actions.some((action) => action.failed === true),
    running,
    actions,
  };
}

/**
 * Folds consecutive read, grep and glob calls into one entry; every call inside still opens
 * on its own. Any other call, a note or an edit ends the streak.
 */
export function groupActions(actions: readonly RunAction[]): ActionEntry[] {
  const entries: ActionEntry[] = [];
  let streak: RunAction[] = [];
  const flush = (): void => {
    if (streak.length >= MIN_GROUP) entries.push(groupOf(streak));
    else for (const action of streak) entries.push({ kind: "action", action });
    streak = [];
  };
  for (const action of actions) {
    if (isHiddenRoutineAction(action)) continue;
    if (isExplore(action)) {
      streak.push(action);
      continue;
    }
    flush();
    entries.push({ kind: "action", action });
  }
  flush();
  return entries;
}

/**
 * Flattens turns into one chronological work timeline so consecutive read/search turns without
 * intervening reasoning fold into a single explore group instead of fragmented one-row turns.
 */
export function buildRunEntries(
  turns: readonly RunTurn[],
  fallbackList: readonly RunAction[],
): RunTimelineEntry[] {
  if (turns.length === 0) return groupActions(fallbackList);
  const timeline: RunTimelineEntry[] = [];
  let pendingActions: RunAction[] = [];
  const flushActions = (): void => {
    if (pendingActions.length === 0) return;
    timeline.push(...groupActions(pendingActions));
    pendingActions = [];
  };
  for (const turn of turns) {
    if (turn.reasoning.length > 0) {
      flushActions();
      timeline.push({ kind: "reasoning", id: `reasoning-${turn.index}`, turn });
    }
    if (turn.actions.length > 0) pendingActions.push(...turn.actions);
  }
  flushActions();
  return timeline;
}

/** The same work as a flat ledger: every call on its own line, a series named once. */
export function ledgerEntries(timeline: readonly RunTimelineEntry[]): RunTimelineEntry[] {
  let last: string | undefined;
  return timeline.flatMap((entry): RunTimelineEntry[] => {
    if (entry.kind === "reasoning") {
      last = undefined;
      return [entry];
    }
    const actions = entry.kind === "group" ? entry.actions : [entry.action];
    return actions.map((action) => {
      const repeat = action.label === last && !action.subagent;
      last = action.label;
      return { kind: "action", action, repeat };
    });
  });
}
