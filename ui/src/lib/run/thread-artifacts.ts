import {
  fileDiff,
  fileKind,
  formatDuration,
  patchDiff,
  terminalData,
  terminalLines,
} from "../agent";
import { answerBody } from "../markdown/answer-body";
import { splitAnswerStream } from "../markdown/summary-stream";
import type { MessageActor, MessageImage } from "../message-types";
import { nextId, nowIso } from "../run-helpers";
import type {
  AgentToolResult,
  DiffFile,
  RunAction,
  RunSummary,
  RunTurn,
  TerminalLine,
  ThreadItem,
} from "../types";
import { answerDisplayText } from "../ui-polish";

export type AnswerItem = Extract<ThreadItem, { kind: "answer" }>;
export type RunItem = Extract<ThreadItem, { kind: "run" }>;

export interface ContinuationSnapshot {
  runIndex: number;
  runStarted: number;
  runElapsedMs: number;
  turnOffset: number;
  summary: RunSummary;
}

export interface AnswerTracker {
  index: number | null;
  finished: boolean;
  raw: string;
}

export function createAnswerTracker(): AnswerTracker {
  return { index: null, finished: false, raw: "" };
}

export function resetAnswerTracker(tracker: AnswerTracker): void {
  tracker.index = null;
  tracker.finished = false;
  tracker.raw = "";
}

export function currentAnswer(
  items: readonly ThreadItem[],
  tracker: AnswerTracker,
): AnswerItem | undefined {
  if (tracker.index === null) return undefined;
  const item = items[tracker.index];
  return item?.kind === "answer" ? item : undefined;
}

export function ensureAnswerItem(
  items: readonly ThreadItem[],
  tracker: AnswerTracker,
  push: (item: ThreadItem) => void,
): AnswerItem {
  const existing = currentAnswer(items, tracker);
  if (existing && !tracker.finished) return existing;
  tracker.raw = "";
  tracker.finished = false;
  const item = createAnswerItem();
  push(item);
  tracker.index = items.length - 1;
  return item;
}

export function appendAnswerText(
  items: readonly ThreadItem[],
  tracker: AnswerTracker,
  text: string,
  push: (item: ThreadItem) => void,
): void {
  const item = ensureAnswerItem(items, tracker, push);
  tracker.raw += text;
  applyAnswerChunk(item, tracker.raw);
}

export function resetStreamingAnswer(items: readonly ThreadItem[], tracker: AnswerTracker): void {
  if (tracker.finished) return;
  tracker.raw = "";
  const item = currentAnswer(items, tracker);
  if (!item) return;
  item.text = "";
  delete item.summaryHtml;
  delete item.summaryVariant;
  delete item.summaryComplete;
  item.complete = false;
  item.streaming = true;
}

export function settleMainAnswer(
  items: ThreadItem[],
  tracker: AnswerTracker,
  text: string,
  summary: string | undefined,
  push: (item: ThreadItem) => void,
): void {
  const body = answerBody(text);
  if (body !== text && !tracker.finished) resetStreamingAnswer(items, tracker);
  text = body;
  if (summary !== undefined && answerBody(summary) !== summary) summary = undefined;
  if (text.length > 0 || summary !== undefined) {
    const item = ensureAnswerItem(items, tracker, push);
    tracker.raw = applyAnswerText(item, text, summary);
    item.streaming = false;
  } else if (tracker.index !== null && !tracker.finished) {
    const entry = items[tracker.index];
    if (entry?.kind === "answer") {
      if (entry.text.trim().length === 0 && entry.summaryHtml === undefined) {
        items.splice(tracker.index, 1);
        tracker.index = null;
        tracker.raw = "";
      } else {
        entry.streaming = false;
      }
    }
  }
  tracker.finished = true;
}

export function createAnswerItem(): AnswerItem {
  return { kind: "answer", id: nextId("ans"), text: "", at: nowIso(), streaming: true };
}

export function createRunItem(
  progress: Pick<RunSummary, "duration" | "startedAt" | "actions" | "list" | "turns" | "files">,
  prompt: string,
): RunItem {
  return {
    kind: "run",
    id: nextId("run"),
    summary: { ...progress, criteria: 0, text: "", files: [], prompt, live: true },
  };
}

export function buildRunProgress(
  runStarted: number,
  actions: ReadonlyMap<string, RunAction>,
  turns: readonly RunTurn[],
  files: ReadonlyMap<string, DiffFile>,
  timestamp = Date.now(),
): Pick<RunSummary, "duration" | "startedAt" | "actions" | "list" | "turns" | "files"> {
  return {
    duration: formatDuration(Math.max(0, timestamp - (runStarted || timestamp))),
    ...(runStarted ? { startedAt: runStarted } : {}),
    actions: actions.size,
    list: [...actions.values()],
    turns: visibleTurns(turns),
    files: summaryFiles(files),
  };
}

/** Updates an answer item with streamed or completed text and optional HTML summary or status. */
export function applyAnswerText(
  item: AnswerItem,
  text: string,
  summary: string | undefined,
): string {
  const streamed = splitAnswerStream(text);
  const isStatus = summary === undefined && streamed.started && streamed.variant === "status";
  const html = summary !== undefined ? summary : streamed.started ? streamed.summary : undefined;
  const display =
    summary !== undefined
      ? answerDisplayText(text, summary)
      : streamed.started
        ? streamed.text
        : text;
  item.text = display;
  if (html !== undefined && html.trim().length > 0) {
    item.summaryHtml = html;
    item.summaryVariant = isStatus ? "status" : "summary";
    item.summaryComplete = true;
    item.complete = !isStatus;
    item.streaming = false;
  } else if (item.summaryHtml !== undefined) {
    delete item.summaryHtml;
    delete item.summaryVariant;
    delete item.summaryComplete;
  }
  return display;
}

/** Appends a text chunk to an in-flight answer stream and updates the item in place. */
export function applyAnswerChunk(item: AnswerItem, raw: string): void {
  const split = splitAnswerStream(raw);
  item.text = answerBody(split.text, true);
  if (split.started) {
    item.summaryHtml = split.summary;
    item.summaryVariant = split.variant ?? "summary";
    item.summaryComplete = false;
    item.complete = false;
  } else if (item.summaryHtml !== undefined) {
    delete item.summaryHtml;
    delete item.summaryVariant;
    delete item.summaryComplete;
  }
}

/** The call saved a checkpoint: the history pane has a new entry. */
export function hasCheckpoint(result: AgentToolResult): boolean {
  const data = result.data;
  return Boolean(data && typeof data === "object" && "checkpointId" in data);
}

/** Applies a file or multi-file patch diff from a tool result into the session map. */
export function recordFileDiff(files: Map<string, DiffFile>, result: AgentToolResult): boolean {
  const diff = fileDiff(result);
  if (diff) {
    if (!(diff.add > 0 || diff.del > 0 || diff.state === "A" || !files.has(diff.path))) {
      return false;
    }
    // ponytail: the pane shows the latest diff per file, not a cumulative session diff.
    files.set(diff.path, {
      path: diff.path,
      kind: fileKind(diff.path),
      state: diff.state,
      add: diff.add,
      del: diff.del,
      hunks: diff.hunks,
    });
    return true;
  }
  const patch = patchDiff(result);
  if (!patch || patch.files.length === 0) return false;
  let updated = false;
  for (const entry of patch.files) {
    if (entry.state === "D") {
      files.delete(entry.path);
      updated = true;
      continue;
    }
    if (entry.from) files.delete(entry.from);
    files.set(entry.path, {
      path: entry.path,
      kind: fileKind(entry.path),
      state: entry.state === "A" ? "A" : "M",
      add: entry.add,
      del: entry.del,
      hunks: entry.hunks,
    });
    updated = true;
  }
  return updated;
}

/** Appends bounded terminal output lines from a tool result. */
export function appendTerminalOutput(
  current: readonly TerminalLine[],
  result: AgentToolResult,
): TerminalLine[] | undefined {
  const terminal = terminalData(result);
  if (!terminal) return undefined;
  return [...current, ...terminalLines(terminal)].slice(-600);
}

export function visibleTurns(turns: readonly RunTurn[]): RunTurn[] {
  return turns
    .filter((turn) => turn.reasoning.length > 0 || turn.actions.length > 0)
    .map((turn) => ({
      ...turn,
      reasoningStreaming: turn.reasoningStreaming ?? false,
      actions: [...turn.actions],
    }));
}

export function summaryFiles(files: ReadonlyMap<string, DiffFile>): RunSummary["files"] {
  return [...files.values()].map((file) => ({
    path: file.path,
    kind: file.kind,
    add: file.add,
    ...(file.del === undefined ? {} : { del: file.del }),
  }));
}

export function userMessage(
  text: string,
  at?: string,
  actor?: MessageActor,
  images?: MessageImage[],
): ThreadItem {
  return {
    kind: "message",
    id: nextId("msg"),
    text,
    ...(actor ? { actor } : {}),
    ...(at ? { at } : {}),
    ...(images?.length ? { images } : {}),
  };
}
