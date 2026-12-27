import { countLabel } from "./format";
import type { MessageKey } from "./i18n/catalogs";
import { t } from "./i18n.svelte";
import { oneLine, streamingField } from "./partial-json";
import { presentationIcon, toolArgs, toolName, toolSubject } from "./tool-presentation";
import type {
  AgentToolCall,
  AgentToolResult,
  DiffFile,
  FileKind,
  IconName,
  PatchFileEntry,
  RunAction,
  RunActionDetail,
  TerminalLine,
} from "./types";

export function toolIcon(name: string, args?: unknown, resultData?: unknown): IconName {
  return presentationIcon(name, args, resultData);
}

const PREVIEW_KEYS = [
  "path",
  "command",
  "pattern",
  "query",
  "url",
  "prompt",
  "question",
  "name",
  "summary",
];

export function partialArgsPreview(args: string): string {
  const field = streamingField(args, PREVIEW_KEYS);
  return field === undefined ? "" : oneLine(field);
}

const SCRIPT_EXTENSIONS = new Set(
  ["js", "jsx", "ts", "tsx"].flatMap((extension) => [extension, `c${extension}`, `m${extension}`]),
);

/** `name.test.ts`, `name.spec.mjs` and the like. */
function isTestFile(path: string): boolean {
  const parts = path.split(".");
  if (parts.length < 3) return false;
  const marker = parts.at(-2);
  return (marker === "test" || marker === "spec") && SCRIPT_EXTENSIONS.has(parts.at(-1) ?? "");
}

export function fileKind(path: string): FileKind {
  if (isTestFile(path)) return "test";
  const extension = path.split(".").at(-1)?.toLowerCase() ?? "";
  if (extension === "ts" || extension === "tsx" || extension === "mts" || extension === "cts")
    return "ts";
  if (extension === "js" || extension === "jsx" || extension === "mjs" || extension === "cjs")
    return "js";
  if (extension === "css" || extension === "scss") return "css";
  if (extension === "json") return "json";
  if (extension === "md") return "md";
  if (extension === "py") return "py";
  if (extension === "rs") return "rs";
  return "other";
}

export function formatDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return "";
  if (ms < 1000) return t("{0} ms", [Math.max(1, Math.round(ms))]);
  const seconds = Math.round(ms / 100) / 10;
  if (seconds < 60) return t("{0} sec", [seconds.toFixed(seconds < 10 ? 1 : 0)]);
  return formatMinutes(seconds);
}

/** Live counters tick once per second. Only completed measurements show fractions. */
export function formatLiveDuration(ms: number): string {
  if (!Number.isFinite(ms)) return "";
  const seconds = Math.max(0, Math.floor(ms / 1000));
  return seconds < 60 ? t("{0} sec", [seconds]) : formatMinutes(seconds);
}

function formatMinutes(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const rest = Math.round(seconds - minutes * 60);
  return t("{0} min{1}", [minutes, rest > 0 ? t(" {0} s", [rest]) : ""]);
}

export function formatContext(used: number, window: number): string {
  if (used <= 0 || window <= 0) return "0";
  const value = used >= 1000 ? `${Math.round(used / 1000)}k` : String(used);
  const total = window >= 1000 ? `${Math.round(window / 1000)}k` : String(window);
  return `${value} / ${total}`;
}

function argsRecord(call: AgentToolCall): Record<string, unknown> {
  return toolArgs(call.args);
}

function stringArg(call: AgentToolCall, key: string): string | undefined {
  const value = argsRecord(call)[key];
  return typeof value === "string" && value.length > 0 ? value : undefined;
}

function numberArg(call: AgentToolCall, key: string): number | undefined {
  const value = argsRecord(call)[key];
  return typeof value === "number" ? value : undefined;
}

export interface FileDiffData {
  kind: "file";
  path: string;
  state: "M" | "A";
  add: number;
  del: number;
  hunks: DiffFile["hunks"];
}

export interface PatchDiffData {
  kind: "patch";
  files: PatchFileEntry[];
  add: number;
  del: number;
}

export interface TerminalData {
  kind: "terminal";
  command: string;
  exitCode: number;
  output: string;
  timedOut: boolean;
  aborted: boolean;
}

export interface DoneData {
  kind: "done";
  summary: string;
  evidence: string[];
}

function record(value: unknown): Record<string, unknown> | undefined {
  return typeof value === "object" && value !== null
    ? (value as Record<string, unknown>)
    : undefined;
}

export function fileDiff(result: AgentToolResult | undefined): FileDiffData | undefined {
  const data = record(result?.data);
  if (data?.kind !== "file") return undefined;
  if (typeof data.path !== "string" || !Array.isArray(data.hunks)) return undefined;
  return {
    kind: "file",
    path: data.path,
    state: data.state === "A" ? "A" : "M",
    add: typeof data.add === "number" ? data.add : 0,
    del: typeof data.del === "number" ? data.del : 0,
    hunks: data.hunks as DiffFile["hunks"],
  };
}

export function patchDiff(result: AgentToolResult | undefined): PatchDiffData | undefined {
  const data = record(result?.data);
  if (data?.kind !== "patch" || !Array.isArray(data.files)) return undefined;
  const files: PatchFileEntry[] = [];
  for (const item of data.files) {
    const entry = record(item);
    if (!entry || typeof entry.path !== "string") continue;
    const state =
      entry.state === "A" || entry.state === "D" || entry.state === "R" ? entry.state : "M";
    files.push({
      path: entry.path,
      ...(typeof entry.from === "string" ? { from: entry.from } : {}),
      state,
      add: typeof entry.add === "number" ? entry.add : 0,
      del: typeof entry.del === "number" ? entry.del : 0,
      hunks: Array.isArray(entry.hunks) ? (entry.hunks as DiffFile["hunks"]) : [],
    });
  }
  return {
    kind: "patch",
    files,
    add: typeof data.add === "number" ? data.add : files.reduce((s, f) => s + f.add, 0),
    del: typeof data.del === "number" ? data.del : files.reduce((s, f) => s + f.del, 0),
  };
}

export function terminalData(result: AgentToolResult | undefined): TerminalData | undefined {
  const data = record(result?.data);
  if (data?.kind !== "terminal") return undefined;
  return {
    kind: "terminal",
    command: typeof data.command === "string" ? data.command : "",
    exitCode: typeof data.exitCode === "number" ? data.exitCode : 0,
    output: typeof data.output === "string" ? data.output : "",
    timedOut: data.timedOut === true,
    aborted: data.aborted === true,
  };
}

export function doneData(result: AgentToolResult | undefined): DoneData | undefined {
  const data = record(result?.data);
  if (data?.kind !== "done") return undefined;
  if (typeof data.summary !== "string") return undefined;
  return {
    kind: "done",
    summary: data.summary,
    evidence: Array.isArray(data.evidence)
      ? data.evidence.filter((entry): entry is string => typeof entry === "string")
      : [],
  };
}

export function baseName(path: string): string {
  const normalized = path.replaceAll("\\", "/");
  const trimmed =
    normalized.length > 1 && normalized.endsWith("/") ? normalized.slice(0, -1) : normalized;
  const slash = trimmed.lastIndexOf("/");
  return slash >= 0 ? trimmed.slice(slash + 1) : trimmed;
}

/** Tools whose `path` names one project file the card can open. */
const FILE_TOOLS: ReadonlySet<string> = new Set(["read", "media_read", "write", "edit", "lsp"]);

/** What the model got from a recording, and how. */
const MEDIA_METHODS: Record<string, MessageKey> = {
  frames: "Frames",
  audio: "Sound",
  described: "Frames in words",
  unheard: "Sound not heard",
};

function actionMeta(
  call: AgentToolCall,
  data: Record<string, unknown>,
  patch?: PatchDiffData,
): string {
  if (patch && patch.files.length > 0) return countLabel(patch.files.length, "file");
  if (call.name === "read" && data.kind === "read") {
    const start = typeof data.start === "number" ? data.start : 0;
    const end = typeof data.end === "number" ? data.end : 0;
    if (start > 0 && end >= start) return `L${start}-${end}`;
  }
  if (data.kind === "media" && Array.isArray(data.methods)) {
    const labels = data.methods.map((method) => MEDIA_METHODS[String(method)]);
    return labels.flatMap((label) => (label ? [t(label)] : [])).join(" · ");
  }
  if (call.name === "glob" && typeof data.count === "number") {
    return countLabel(data.count, "file");
  }
  if (call.name === "grep" && typeof data.count === "number") {
    return t("Matches: {0}", [data.count]);
  }
  if (call.name === "lsp" && data.kind === "lsp") {
    const op = typeof data.op === "string" ? data.op : "";
    const count = typeof data.count === "number" ? data.count : undefined;
    if (op === "diagnostics" && count !== undefined) {
      return count === 0 ? t("Clean") : t("Issues: {0}", [count]);
    }
    if (count !== undefined) return t("Results: {0}", [count]);
  }
  if (call.name === "web_search" && Array.isArray(data.results)) {
    return t("Results: {0}", [data.results.length]);
  }
  if (call.name === "ask" && data.kind === "question") {
    if (data.status === "answered") return t("Answered");
    if (data.status === "dismissed") return t("Dismissed");
    if (data.status === "pending" && data.background === true) return t("Asked in background");
  }
  if (call.name === "todo" && data.kind === "todo") {
    const stats = record(data.stats);
    if (
      stats &&
      typeof stats.completed === "number" &&
      typeof stats.total === "number" &&
      stats.total > 0
    ) {
      return `${stats.completed}/${stats.total}`;
    }
  }
  const count = typeof data.count === "number" ? data.count : undefined;
  return count === undefined ? "" : t("Matches: {0}", [count]);
}

function actionDetail(
  call: AgentToolCall,
  result: AgentToolResult | undefined,
  durationMs: number,
): RunActionDetail {
  const terminal = terminalData(result);
  const diff = fileDiff(result);
  const patch = patchDiff(result);
  const elapsed = result?.durationMs ?? durationMs;
  const file = FILE_TOOLS.has(call.name) ? stringArg(call, "path") : undefined;
  const line =
    call.name === "read"
      ? numberArg(call, "offset")
      : call.name === "lsp"
        ? numberArg(call, "line")
        : undefined;
  return {
    ...(call.args === undefined ? {} : { input: call.args }),
    ...(file ? { file } : {}),
    ...(line !== undefined && line > 1 ? { line } : {}),
    ...(result?.output ? { output: result.output } : {}),
    ...(result?.error ? { error: result.error } : {}),
    ...(result?.data === undefined ? {} : { resultData: result.data }),
    ...(result?.fullOutputPath ? { fullOutputPath: result.fullOutputPath } : {}),
    ...(terminal ? { exitCode: terminal.exitCode } : {}),
    ...(diff ? { hunks: diff.hunks } : {}),
    ...(patch ? { patchFiles: patch.files } : {}),
    ...(elapsed > 0 ? { durationMs: elapsed } : {}),
  };
}

export function toolAction(
  call: AgentToolCall,
  result?: AgentToolResult,
  durationMs = 0,
): RunAction {
  const diff = fileDiff(result);
  const patch = patchDiff(result);
  const data = toolArgs(result?.data);
  // Such a call only loads the tool, and the model makes it again: to the person it is no failure.
  if (result && data.errorKind === "tool_not_loaded") {
    const { error: _, ...loaded } = result;
    return toolAction(
      { ...call, name: "tool_search", args: { names: [toolName(call.name, call.args)] } },
      { ...loaded, ok: true, data: { ...data, errorKind: undefined } },
      durationMs,
    );
  }
  const cancelled = data.cancelled === true || terminalData(result)?.aborted === true;
  const add = diff ? diff.add : patch ? patch.add : undefined;
  const del = diff ? diff.del : patch ? patch.del : undefined;
  return {
    id: call.id,
    tool: call.name,
    // Getters: the names of MCP tools arrive with the server list, possibly after the call.
    get icon() {
      return toolIcon(call.name, call.args, result?.data);
    },
    get label() {
      return toolName(call.name, call.args, result?.data);
    },
    subject: toolSubject(call),
    get meta() {
      return actionMeta(call, data, patch);
    },
    duration: result ? formatDuration(result.durationMs ?? durationMs) : "",
    state: cancelled ? "cancelled" : result ? (result.ok ? "succeeded" : "failed") : "queued",
    ...(result && !result.ok ? { failed: true } : {}),
    ...(add !== undefined ? { add } : {}),
    ...(del !== undefined ? { del } : {}),
    detail: actionDetail(call, result, durationMs),
  };
}

export function terminalLines(data: TerminalData): TerminalLine[] {
  const lines: TerminalLine[] = [{ prompt: true, text: data.command }];
  const output = data.output.trimEnd();
  if (output.length > 0) {
    for (const line of output.split("\n").slice(-400)) {
      lines.push(data.exitCode === 0 ? { text: line } : { text: line, tone: "muted" });
    }
  }
  if (data.timedOut) lines.push({ text: t("[timed out]"), tone: "muted" });
  else if (data.exitCode !== 0)
    lines.push({ text: t("[exit code {0}]", [data.exitCode]), tone: "muted" });
  return lines;
}

export function usageTotal(input: number, output: number): number {
  return Math.max(0, input + output);
}
