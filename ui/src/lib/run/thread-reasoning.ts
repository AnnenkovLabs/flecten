import type { RunTurn, ThreadItem } from "../types";
import { visibleTurns } from "./thread-artifacts";
import {
  ensureSegmentTurn,
  hasInterveningDialogue,
  type RunSegment,
  type RunSource,
  sealIdleSegment,
} from "./thread-segments";

export interface ReasoningOwner {
  segment: RunSegment;
  turn: RunTurn;
}

export interface ReasoningTracker {
  owner: Record<RunSource, ReasoningOwner | null>;
  endedAt: Record<RunSource, number>;
}

export function createReasoningTracker(): ReasoningTracker {
  return {
    owner: { main: null, worker: null },
    endedAt: { main: 0, worker: 0 },
  };
}

export function clearReasoningSource(tracker: ReasoningTracker, source: RunSource): void {
  tracker.owner[source] = null;
  tracker.endedAt[source] = 0;
}

export function clearAllReasoning(tracker: ReasoningTracker): void {
  clearReasoningSource(tracker, "main");
  clearReasoningSource(tracker, "worker");
}

export function appendTurnReasoning(
  tracker: ReasoningTracker,
  source: RunSource,
  text: string,
  timestamp: number,
  ensureSegment: (source: RunSource, timestamp: number) => RunSegment,
): RunSegment {
  const existing = tracker.owner[source];
  const segment = existing?.segment ?? ensureSegment(source, timestamp);
  const cursor = segment.cursors[source];
  const turn = existing?.turn ?? ensureSegmentTurn(segment, source);
  if (!existing) tracker.owner[source] = { segment, turn };
  if (cursor.thinkingStartedAt === 0) cursor.thinkingStartedAt = timestamp;
  turn.reasoningStartedAt ??= cursor.thinkingStartedAt;
  turn.reasoning += text;
  turn.reasoningStreaming = true;
  return segment;
}

export function endTurnReasoning(
  tracker: ReasoningTracker,
  items: readonly ThreadItem[],
  source: RunSource,
  fallbackSegment: RunSegment | null,
  restoring: boolean,
  timestamp?: number,
  persistentBoundary = false,
): { segment: RunSegment; sealed: boolean } | null {
  if (persistentBoundary && timestamp !== undefined && tracker.endedAt[source] === 0) {
    tracker.endedAt[source] = timestamp;
  }
  const existing = tracker.owner[source];
  const segment = existing?.segment ?? fallbackSegment;
  if (!segment) return null;
  const cursor = segment.cursors[source];
  const turn = existing?.turn ?? cursor.current;
  if (!turn?.reasoningStreaming) return null;
  turn.reasoningStreaming = false;
  const started =
    turn.reasoningStartedAt ??
    (cursor.thinkingStartedAt || cursor.turnStartedAt || segment.startedAt);
  if (turn.reasoningMs === undefined && started > 0) {
    turn.reasoningMs = Math.max(0, (timestamp ?? Date.now()) - started);
  }
  const superseded = segment.item.summary.live === true && hasInterveningDialogue(items, segment);
  if (superseded) sealIdleSegment(segment, restoring, timestamp ?? Date.now());
  return { segment, sealed: superseded && !segment.item.summary.live };
}

export function finishTurnReasoning(
  tracker: ReasoningTracker,
  items: readonly ThreadItem[],
  source: RunSource,
  reasoning: string,
  restoring: boolean,
  ensureSegment: (source: RunSource, timestamp: number) => RunSegment,
  timestamp?: number,
  reasoningStartedAt?: number,
): { segment: RunSegment; sealed: boolean } | null {
  const existing = tracker.owner[source];
  tracker.owner[source] = null;
  const endedAt = tracker.endedAt[source] || undefined;
  tracker.endedAt[source] = 0;
  if (!existing && reasoning.trim().length === 0) return null;

  const segment = existing?.segment ?? ensureSegment(source, timestamp ?? Date.now());
  const cursor = segment.cursors[source];
  const turn = existing?.turn ?? ensureSegmentTurn(segment, source);
  if (reasoning.length > 0) turn.reasoning = reasoning;
  turn.reasoningStreaming = false;
  if (turn.reasoning.length > 0) {
    const started =
      reasoningStartedAt ??
      turn.reasoningStartedAt ??
      (cursor.thinkingStartedAt || cursor.turnStartedAt || segment.startedAt);
    const end = endedAt !== undefined && endedAt >= started ? endedAt : timestamp;
    if ((!restoring || end !== undefined) && started > 0) {
      turn.reasoningMs = Math.max(0, (end ?? Date.now()) - started);
    }
  }
  cursor.thinkingStartedAt = 0;
  if (turn.reasoning.length === 0) return null;
  const superseded = segment.item.summary.live === true && hasInterveningDialogue(items, segment);
  if (superseded) sealIdleSegment(segment, restoring, timestamp ?? Date.now());
  return { segment, sealed: superseded && !segment.item.summary.live };
}

export function resetTurnReasoning(
  tracker: ReasoningTracker,
  source: RunSource,
  fallbackSegment: RunSegment | null,
): { segment: RunSegment; empty: boolean } | null {
  tracker.endedAt[source] = 0;
  const existing = tracker.owner[source];
  tracker.owner[source] = null;
  const segment = existing?.segment ?? fallbackSegment;
  if (!segment) return null;
  const cursor = segment.cursors[source];
  const turn = existing?.turn ?? cursor.current;
  if (!turn) return null;
  const had = turn.reasoning.length > 0 || turn.reasoningStreaming === true;
  turn.reasoning = "";
  turn.reasoningStreaming = false;
  delete turn.reasoningStartedAt;
  delete turn.reasoningMs;
  cursor.thinkingStartedAt = 0;
  if (!had) return null;
  const empty = segment.actions.size === 0 && visibleTurns(segment.turns).length === 0;
  return { segment, empty };
}
