import repeatedCommandFailure from "../../../prompts/loop/repeated-command-failure.md" with {
  type: "text",
};
import { isObject } from "../../util/json";
import type { ToolCall, ToolResult } from "../types";

const REPEAT_THRESHOLD = 3;
export const HARD_FAILURE_REPEAT_LIMIT = 12;
const READ_REPEAT_THRESHOLD = 3;
const POLL_REPEAT_THRESHOLD = 4;
const CYCLE_WINDOW = 6;
const READ_CYCLE_WINDOW = 8;
const TEMPLATE = repeatedCommandFailure.trim();

export type RepeatKind =
  | "shell_repeat"
  | "read_repeat"
  | "poll_repeat"
  | "tool_error_repeat"
  | "oscillating_cycle";

export interface RepeatedCommandHit {
  readonly kind: RepeatKind;
  readonly count: number;
  readonly exitCode: number;
  readonly notice: string;
  readonly abort?: boolean;
}

function renderNotice(count: number, exitCode: number): string {
  return TEMPLATE.replaceAll("{{count}}", String(count)).replaceAll(
    "{{exitCode}}",
    String(exitCode),
  );
}

function shellCommandKey(call: ToolCall): string | undefined {
  const args = isObject(call.args) ? call.args : undefined;
  if (!args) return undefined;
  if (call.name === "bash") {
    if (args.background === true) return undefined;
    if (typeof args.command !== "string") return undefined;
    const cwd = typeof args.cwd === "string" ? args.cwd.trim() : ".";
    return JSON.stringify(["bash", cwd, args.command.trim()]);
  }
  if (call.name === "terminal") {
    if (args.op !== "run" || typeof args.command !== "string") return undefined;
    const cwd = typeof args.cwd === "string" ? args.cwd.trim() : ".";
    return JSON.stringify(["terminal", cwd, args.command.trim()]);
  }
  return undefined;
}

function genericCallKey(call: ToolCall): string {
  try {
    return `${call.name}:${JSON.stringify(call.args ?? {})}`;
  } catch {
    return call.name;
  }
}

const READ_ONLY_TOOLS = new Set(["read", "grep", "glob", "list", "lsp", "web_search", "web_fetch"]);
const JOB_POLL_OPS = new Set(["wait", "output", "list", "status"]);
const TERMINAL_POLL_OPS = new Set(["read", "list", "status"]);
const TASK_POLL_OPS = new Set(["list", "status", "wait"]);

function operationOf(args: Record<string, unknown>): string | undefined {
  if (typeof args.operation === "string") return args.operation;
  if (typeof args.op === "string") return args.op;
  return undefined;
}

function isPollingOrReadOnlyCall(call: ToolCall): boolean {
  if (READ_ONLY_TOOLS.has(call.name)) return true;
  const args = isObject(call.args) ? call.args : {};
  const op = operationOf(args);
  if (call.name === "jobs") return op === undefined || JOB_POLL_OPS.has(op);
  if (call.name === "terminal") return op !== undefined && TERMINAL_POLL_OPS.has(op);
  if (call.name === "worker") return op === "status";
  if (call.name === "task") return op !== undefined && TASK_POLL_OPS.has(op);
  if (call.name === "bash") return args.background !== true && typeof args.command === "string";
  return false;
}

function outputSignature(output: string): string {
  const trimmed = output.trim();
  if (trimmed.length === 0) return "empty";
  if (trimmed.length <= 320) return `${trimmed.length}:${trimmed}`;
  return `${trimmed.length}:${trimmed.slice(0, 160)}|${trimmed.slice(-160)}`;
}

function isAlternatingPair(items: readonly string[], window: number): boolean {
  if (items.length !== window || items[0] === items[1]) return false;
  for (let i = 2; i < window; i += 1) {
    if (items[i] !== items[i % 2]) return false;
  }
  return true;
}

/**
 * General doom-loop detector (KV-cache safe: appends trailing notices without mutating history):
 * 1. Consecutive identical failing shell runs (>= 3 with same non-zero exit code).
 * 2. Consecutive identical failing calls of any tool (edit, apply_patch, web_fetch, MCP, etc.).
 * 3. Consecutive identical redundant `read` calls on the same path/slice.
 * 4. Consecutive identical succeeding polling/read-only calls with no output change (>= 4).
 * 5. 2-step oscillating failure loops (A -> B -> A -> B -> A -> B) and read-only cycles (4x).
 */
export class CommandRepeatTracker {
  constructor(private readonly pollThreshold = POLL_REPEAT_THRESHOLD) {}

  #lastShellKey: string | undefined;
  #shellCount = 0;
  #lastFailKey: string | undefined;
  #failCount = 0;
  #lastReadKey: string | undefined;
  #readCount = 0;
  #lastPollKey: string | undefined;
  #pollCount = 0;
  readonly #recentSignatures: string[] = [];
  readonly #recentReadOnlySignatures: string[] = [];

  observe(call: ToolCall, result: ToolResult): RepeatedCommandHit | undefined {
    const commandKey = shellCommandKey(call);
    if (commandKey !== undefined) {
      const data = isObject(result.data) ? result.data : undefined;
      const exitCode = typeof data?.exitCode === "number" ? data.exitCode : undefined;
      if (result.ok || exitCode === undefined || exitCode === 0) {
        this.#lastShellKey = undefined;
        this.#shellCount = 0;
      } else {
        const key = `${commandKey}:${exitCode}`;
        this.#shellCount = key === this.#lastShellKey ? this.#shellCount + 1 : 1;
        this.#lastShellKey = key;
        if (this.#shellCount >= REPEAT_THRESHOLD) {
          return {
            kind: "shell_repeat",
            count: this.#shellCount,
            exitCode,
            notice: renderNotice(this.#shellCount, exitCode),
            ...(this.#shellCount >= HARD_FAILURE_REPEAT_LIMIT ? { abort: true } : {}),
          };
        }
      }
    }

    // Track redundant identical reads
    if (call.name === "read" && result.ok) {
      const readKey = genericCallKey(call);
      this.#readCount = readKey === this.#lastReadKey ? this.#readCount + 1 : 1;
      this.#lastReadKey = readKey;
      if (this.#readCount >= READ_REPEAT_THRESHOLD) {
        return {
          kind: "read_repeat",
          count: this.#readCount,
          exitCode: 0,
          notice: `<system-reminder>You have called read with the exact same arguments ${this.#readCount} times in a row. Reuse the content already in context or read a different range.</system-reminder>`,
        };
      }
    } else if (call.name !== "read") {
      this.#lastReadKey = undefined;
      this.#readCount = 0;
    }

    // Track consecutive identical succeeding polling/read-only calls with unchanged output
    const readOnly = result.ok && isPollingOrReadOnlyCall(call);
    const readOnlySig = readOnly
      ? `${commandKey ?? genericCallKey(call)}:${outputSignature(result.output)}`
      : undefined;
    if (readOnly && call.name !== "read" && readOnlySig !== undefined) {
      this.#pollCount = readOnlySig === this.#lastPollKey ? this.#pollCount + 1 : 1;
      this.#lastPollKey = readOnlySig;
      if (this.#pollCount >= this.pollThreshold) {
        return {
          kind: "poll_repeat",
          count: this.#pollCount,
          exitCode: 0,
          notice: `<system-reminder>Tool "${call.name}" returned the exact same output ${this.#pollCount} times in a row with no progress. Stop polling with identical arguments, inspect the state differently, or move on.</system-reminder>`,
        };
      }
    } else {
      this.#lastPollKey = undefined;
      this.#pollCount = 0;
    }

    // Track repeated identical failures on any non-shell tool
    const failSig = `${genericCallKey(call)}:${result.ok ? "ok" : (result.error ?? "fail").slice(0, 120)}`;
    if (!result.ok && commandKey === undefined) {
      this.#failCount = failSig === this.#lastFailKey ? this.#failCount + 1 : 1;
      this.#lastFailKey = failSig;
      if (this.#failCount >= REPEAT_THRESHOLD) {
        return {
          kind: "tool_error_repeat",
          count: this.#failCount,
          exitCode: 1,
          notice: `<system-reminder>Tool "${call.name}" has failed identically ${this.#failCount} times in a row. Step back, inspect the root cause, and change your approach instead of retrying the same arguments.</system-reminder>`,
          ...(this.#failCount >= HARD_FAILURE_REPEAT_LIMIT ? { abort: true } : {}),
        };
      }
    } else if (result.ok) {
      this.#lastFailKey = undefined;
      this.#failCount = 0;
    }

    // Track 2-step oscillating loops containing at least one failure (A, B, A, B, A, B)
    this.#recentSignatures.push(failSig);
    if (this.#recentSignatures.length > CYCLE_WINDOW) this.#recentSignatures.shift();
    if (!result.ok && isAlternatingPair(this.#recentSignatures, CYCLE_WINDOW)) {
      this.#recentSignatures.length = 0;
      return {
        kind: "oscillating_cycle",
        count: 3,
        exitCode: 1,
        notice: `<system-reminder>Detected a repeating 2-step failure loop across recent tool calls. Pause, reconsider the assumptions behind your last edit/command, and try a different strategy.</system-reminder>`,
      };
    }

    // Track 2-step oscillating succeeding read-only/polling cycles (A, B, A, B, A, B, A, B)
    if (readOnlySig !== undefined) {
      this.#recentReadOnlySignatures.push(readOnlySig);
      if (this.#recentReadOnlySignatures.length > READ_CYCLE_WINDOW) {
        this.#recentReadOnlySignatures.shift();
      }
      if (isAlternatingPair(this.#recentReadOnlySignatures, READ_CYCLE_WINDOW)) {
        this.#recentReadOnlySignatures.length = 0;
        return {
          kind: "oscillating_cycle",
          count: READ_CYCLE_WINDOW / 2,
          exitCode: 0,
          notice: `<system-reminder>Detected a repeating 2-step read-only tool loop with identical outputs across ${READ_CYCLE_WINDOW} consecutive calls. Reuse the information already gathered and take a concrete next step instead of alternating the same queries.</system-reminder>`,
        };
      }
    } else {
      this.#recentReadOnlySignatures.length = 0;
    }

    return undefined;
  }

  apply(call: ToolCall, result: ToolResult): ToolResult {
    const hit = this.observe(call, result);
    if (!hit) return result;
    const notice = [result.notice, hit.notice]
      .filter((entry): entry is string => typeof entry === "string" && entry.length > 0)
      .join("\n\n");
    return { ...result, notice };
  }
}
