import type { ImageProgress } from "../../../../shared/image-generation";
import { formatDuration } from "../agent";
import { answerBody } from "../markdown/answer-body";
import type {
  DiffFile,
  PendingToolCall,
  RunAction,
  RunSummary,
  RunTurn,
  ThreadItem,
} from "../types";
import {
  type AnswerTracker,
  buildRunProgress,
  createRunItem,
  type RunItem,
  visibleTurns,
} from "./thread-artifacts";

export type { ImageProgress };

export function upsertPendingCall(
  calls: readonly PendingToolCall[],
  index: number,
  name?: string,
  delta?: string,
): PendingToolCall[] {
  const existing = calls.find((call) => call.index === index);
  return existing
    ? calls.map((call) =>
        call.index === index
          ? { ...call, name: name ?? call.name, args: call.args + (delta ?? "") }
          : call,
      )
    : [{ index, name: name ?? "", args: delta ?? "" }];
}

export function closeLiveSegments(
  segments: readonly RunSegment[],
  options: { stopReason?: string | undefined; restoring: boolean; timestamp?: number | undefined },
): void {
  for (const segment of segments) {
    if (segment.item.summary.live) closeSegment(segment, options);
  }
}

export function sealIdleSegment(
  segment: RunSegment | null,
  restoring: boolean,
  timestamp: number,
): void {
  if (!segment?.item.summary.live) return;
  const hasRunning = [...segment.actions.values()].some((action) => action.running);
  const hasStreamingReasoning = segment.turns.some((turn) => turn.reasoningStreaming);
  if (!hasRunning && !hasStreamingReasoning) {
    closeSegment(segment, { stopReason: "end", restoring, timestamp });
  }
}

export function resolveThreadApproval(
  items: readonly ThreadItem[],
  id: string,
  choice: "allow_once" | "allow_session" | "allow_always" | "deny",
  by: "user" | "timeout" | "aborted" | "policy" | "persistence",
): void {
  for (const item of items) {
    if (item.kind === "approval" && item.approval.id === id) {
      item.state = choice;
      item.by = by;
    }
  }
}

export function interruptLiveSegments(segments: readonly RunSegment[]): void {
  for (const segment of segments) {
    if (segment.item.summary.live) interruptSegmentTools(segment);
  }
}

export function refreshLiveSegments(segments: readonly RunSegment[]): void {
  for (const segment of segments) {
    if (segment.item.summary.live) refreshSegment(segment, true);
  }
}

export function appendActionOutput(action: RunAction, text: string, image?: ImageProgress): void {
  if (image) {
    const images = [...(action.detail?.images ?? [])];
    // A step without a new draft keeps the one already on screen.
    images[image.index] = { ...images[image.index], ...image };
    action.detail = { ...action.detail, images };
    return;
  }
  action.detail = {
    ...action.detail,
    output: ((action.detail?.output ?? "") + text).slice(-64_000),
  };
}

export function insertRunSegment(
  items: ThreadItem[],
  created: RunItem,
  source: RunSource,
  answerIndex: number | null,
  answerFinished: boolean,
  push: (item: ThreadItem) => void,
): { item: RunItem; nextAnswerIndex: number | null } {
  if (source === "main" && answerIndex !== null && !answerFinished) {
    items.splice(answerIndex, 0, created);
    return { item: items[answerIndex] as RunItem, nextAnswerIndex: answerIndex + 1 };
  }
  push(created);
  return { item: items[items.length - 1] as RunItem, nextAnswerIndex: answerIndex };
}

export type RunSource = "main" | "worker";

export interface TurnCursor {
  current: RunTurn | null;
  turnOffset: number;
  turnStartedAt: number;
  thinkingStartedAt: number;
}

export interface RunSegment {
  item: RunItem;
  source: RunSource;
  startedAt: number;
  elapsedMs: number;
  actions: Map<string, RunAction>;
  actionTurns: Map<string, RunTurn>;
  turns: RunTurn[];
  files: Map<string, DiffFile>;
  done: { summary: string; evidence: string[] } | null;
  cursors: Record<RunSource, TurnCursor>;
}

export interface ContinuationSnapshot {
  segment: RunSegment;
  startedAt: number;
  elapsedMs: number;
  turnOffset: number;
  summary: RunSummary;
}

export function createTurnCursor(): TurnCursor {
  return { current: null, turnOffset: 0, turnStartedAt: 0, thinkingStartedAt: 0 };
}

export function createSegment(item: RunItem, source: RunSource, startedAt: number): RunSegment {
  return {
    item,
    source,
    startedAt,
    elapsedMs: 0,
    actions: new Map(),
    actionTurns: new Map(),
    turns: [],
    files: new Map(),
    done: null,
    cursors: { main: createTurnCursor(), worker: createTurnCursor() },
  };
}

export function hasInterveningDialogue(items: readonly ThreadItem[], segment: RunSegment): boolean {
  const index = items.indexOf(segment.item);
  if (index < 0) return true;
  for (let cursor = index + 1; cursor < items.length; cursor += 1) {
    const entry = items[cursor];
    if (entry?.kind === "message") return true;
    // A scheduled compaction waits below the work it will interrupt; a real one splits it.
    if (entry?.kind === "compaction" && entry.state !== "scheduled") return true;
    if (
      entry?.kind === "answer" &&
      !entry.streaming &&
      (entry.text.trim().length > 0 || entry.summaryHtml !== undefined)
    ) {
      return true;
    }
  }
  return false;
}

export function reactivateSegment(
  segment: RunSegment,
  source: RunSource,
  timestamp: number,
  optimistic: boolean,
): ContinuationSnapshot | null {
  const cursor = segment.cursors[source];
  const snapshot = optimistic
    ? {
        segment,
        startedAt: segment.startedAt,
        elapsedMs: segment.elapsedMs,
        turnOffset: cursor.turnOffset,
        summary: segment.item.summary,
      }
    : null;
  cursor.turnOffset = segment.turns.reduce(
    (max, turn) => Math.max(max, turn.index),
    cursor.turnOffset,
  );
  segment.startedAt = timestamp - segment.elapsedMs;
  cursor.turnStartedAt = 0;
  cursor.thinkingStartedAt = 0;
  cursor.current = null;
  segment.done = null;
  const { finishedAt: _finished, ...rest } = segment.item.summary;
  segment.item.summary = {
    ...rest,
    startedAt: segment.startedAt,
    live: true,
    failed: false,
    stopped: false,
  };
  return snapshot;
}

export function restoreContinuationSnapshot(snap: ContinuationSnapshot): void {
  snap.segment.startedAt = snap.startedAt;
  snap.segment.elapsedMs = snap.elapsedMs;
  snap.segment.cursors.main.turnOffset = snap.turnOffset;
  snap.segment.item.summary = snap.summary;
}

function nextTurnIndex(segment: RunSegment, source: RunSource): number {
  return (
    segment.turns.reduce(
      (highest, turn) => Math.max(highest, turn.index),
      segment.cursors[source].turnOffset,
    ) + 1
  );
}

export function startSegmentTurn(
  segment: RunSegment,
  source: RunSource,
  index: number,
  timestamp: number,
): RunTurn {
  const cursor = segment.cursors[source];
  if (cursor.current) cursor.current.reasoningStreaming = false;
  cursor.turnStartedAt = timestamp;
  cursor.thinkingStartedAt = 0;
  const turnIndex = source === "main" ? cursor.turnOffset + index : nextTurnIndex(segment, source);
  const existing =
    source === "main" ? segment.turns.find((turn) => turn.index === turnIndex) : undefined;
  const turn: RunTurn = existing ?? {
    index: turnIndex,
    reasoning: "",
    reasoningStreaming: false,
    actions: [],
  };
  if (!existing) segment.turns.push(turn);
  cursor.current = turn;
  return turn;
}

export function ensureSegmentTurn(segment: RunSegment, source: RunSource): RunTurn {
  const cursor = segment.cursors[source];
  if (cursor.current) return cursor.current;
  const turn: RunTurn = {
    index: nextTurnIndex(segment, source),
    reasoning: "",
    reasoningStreaming: false,
    actions: [],
  };
  segment.turns.push(turn);
  cursor.current = turn;
  return turn;
}

export function openRunSegment(options: {
  items: ThreadItem[];
  segments: RunSegment[];
  source: RunSource;
  prompt: string;
  runStarted: number;
  runHasSegment: boolean;
  pending: { turn?: number | undefined; timestamp: number };
  answer: AnswerTracker;
  timestamp: number;
  push: (item: ThreadItem) => void;
}): RunSegment {
  const { source, pending, timestamp } = options;
  const startedAt =
    source === "main" && !options.runHasSegment && options.runStarted > 0
      ? options.runStarted
      : pending.turn !== undefined && pending.timestamp > 0
        ? pending.timestamp
        : timestamp;
  const created = createRunItem(
    buildRunProgress(startedAt, new Map(), [], new Map(), timestamp),
    options.prompt,
  );
  const { item, nextAnswerIndex } = insertRunSegment(
    options.items,
    created,
    source,
    options.answer.index,
    options.answer.finished,
    options.push,
  );
  options.answer.index = nextAnswerIndex;
  const segment = createSegment(item, source, startedAt);
  options.segments.push(segment);
  return segment;
}

export function removeRunSegment(
  items: ThreadItem[],
  segments: RunSegment[],
  segment: RunSegment,
  answer: AnswerTracker,
  activeSegment: RunSegment | null,
): RunSegment | null {
  const itemIndex = items.indexOf(segment.item);
  if (itemIndex >= 0) {
    items.splice(itemIndex, 1);
    if (answer.index !== null && itemIndex < answer.index) answer.index -= 1;
  }
  const segIndex = segments.indexOf(segment);
  if (segIndex >= 0) segments.splice(segIndex, 1);
  return activeSegment === segment
    ? (segments.findLast((entry) => entry.item.summary.live) ?? null)
    : activeSegment;
}

export function settleTalkerAnswer(
  answer: Extract<ThreadItem, { kind: "answer" }> | undefined,
  items: readonly ThreadItem[],
  activeSegment: RunSegment | null,
  restoring: boolean,
  timestamp?: number,
): void {
  if (answer) {
    answer.streaming = false;
    if (answer.summaryHtml !== undefined) answer.summaryComplete = true;
  }
  if (activeSegment && hasInterveningDialogue(items, activeSegment)) {
    sealIdleSegment(activeSegment, restoring, timestamp ?? Date.now());
  }
}

export function finalizeRunAnswer(
  answer: Extract<ThreadItem, { kind: "answer" }> | undefined,
  activeSegment: RunSegment | null,
  summary: string,
  failed: boolean,
  pushFallback: (text: string) => void,
): void {
  summary = answerBody(summary);
  if (answer) {
    answer.streaming = false;
    if (answer.text.length === 0 && !failed && !answer.summaryHtml && summary.length > 0) {
      answer.text = summary;
    }
    return;
  }
  if (!failed && !activeSegment?.done && summary.length > 0) pushFallback(summary);
}

export function setSegmentAction(segment: RunSegment, source: RunSource, action: RunAction): void {
  segment.actions.set(action.id, action);
  const turn = segment.actionTurns.get(action.id) ?? ensureSegmentTurn(segment, source);
  const index = turn.actions.findIndex((entry) => entry.id === action.id);
  if (index >= 0) turn.actions[index] = action;
  else turn.actions.push(action);
  segment.actionTurns.set(action.id, turn);
}

export function refreshSegment(segment: RunSegment, live: boolean, timestamp = Date.now()): void {
  segment.item.summary = {
    ...segment.item.summary,
    ...buildRunProgress(
      segment.startedAt,
      segment.actions,
      segment.turns,
      segment.files,
      timestamp,
    ),
    live,
  };
}

/** Updates only duration and turns during reasoning streaming without re-cloning action/file lists. */
export function refreshReasoningSegment(
  segment: RunSegment,
  live: boolean,
  timestamp = Date.now(),
): void {
  segment.item.summary = {
    ...segment.item.summary,
    duration: formatDuration(Math.max(0, timestamp - (segment.startedAt || timestamp))),
    turns: visibleTurns(segment.turns),
    live,
  };
}

/** Replaces a single action in place across segment maps and published summary without full cloning. */
export function syncSegmentAction(segment: RunSegment, callId: string, action: RunAction): boolean {
  if (!segment.actions.has(callId)) return false;
  segment.actions.set(callId, action);
  const turn = segment.actionTurns.get(callId);
  if (turn) {
    const pos = turn.actions.findIndex((entry) => entry.id === callId);
    if (pos >= 0) turn.actions[pos] = action;
  }
  const summary = segment.item.summary;
  const listIndex = summary.list.findIndex((entry) => entry.id === callId);
  if (listIndex >= 0) summary.list[listIndex] = action;
  for (const visibleTurn of summary.turns) {
    const pos = visibleTurn.actions.findIndex((entry) => entry.id === callId);
    if (pos >= 0) {
      visibleTurn.actions[pos] = action;
      break;
    }
  }
  return true;
}

export function syncWorkerAction(
  items: readonly ThreadItem[],
  callId: string,
  action: RunAction,
): boolean {
  let updated = false;
  for (const row of items) {
    if (row.kind !== "worker") continue;
    const index = row.actions.findIndex((entry) => entry.id === callId);
    if (index >= 0) {
      row.actions[index] = action;
      updated = true;
    }
  }
  return updated;
}

export function interruptSegmentTools(segment: RunSegment): void {
  for (const action of segment.actions.values()) {
    if (action.running || action.state === "queued") action.state = "interrupted";
    delete action.running;
  }
  for (const turn of segment.turns) turn.reasoningStreaming = false;
  segment.item.summary = {
    ...segment.item.summary,
    turns: visibleTurns(segment.turns),
    live: false,
  };
}

export function closeSegment(
  segment: RunSegment,
  options: { stopReason?: string | undefined; restoring: boolean; timestamp?: number | undefined },
): void {
  const end = options.timestamp ?? Date.now();
  segment.elapsedMs = Math.max(0, end - (segment.startedAt || end));
  for (const source of ["main", "worker"] as const) {
    const cursor = segment.cursors[source];
    for (const turn of segment.turns) {
      if (turn.reasoningStreaming && (!options.restoring || options.timestamp !== undefined)) {
        const started =
          turn.reasoningStartedAt ??
          (cursor.thinkingStartedAt || cursor.turnStartedAt || segment.startedAt);
        if (started > 0) turn.reasoningMs = Math.max(0, end - started);
      }
      turn.reasoningStreaming = false;
    }
    cursor.thinkingStartedAt = 0;
    cursor.current = null;
  }
  segment.item.summary = {
    ...segment.item.summary,
    ...buildRunProgress(
      segment.startedAt,
      segment.actions,
      segment.turns,
      segment.files,
      options.timestamp,
    ),
    criteria: segment.done?.evidence.length ?? 0,
    text: segment.done?.summary ?? "",
    finishedAt: end,
    live: false,
    failed: options.stopReason === "error" || options.stopReason === "max_turns",
    stopped: options.stopReason === "stopped",
  };
  interruptSegmentTools(segment);
}
