import repeatedCommandFailure from "../../../prompts/loop/repeated-command-failure.md" with {
  type: "text",
};
import { isObject } from "../../util/json";
import type { ToolCall, ToolResult } from "../types";

const REPEAT_THRESHOLD = 3;
const READ_REPEAT_THRESHOLD = 3;
const CYCLE_WINDOW = 6;
const TEMPLATE = repeatedCommandFailure.trim();

export type RepeatKind = "shell_repeat" | "read_repeat" | "tool_error_repeat" | "oscillating_cycle";

export interface RepeatedCommandHit {
  readonly kind: RepeatKind;
  readonly count: number;
  readonly exitCode: number;
  readonly notice: string;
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

/**
 * General doom-loop detector (KV-cache safe: appends trailing notices without mutating history):
 * 1. Consecutive identical failing shell runs (>= 3 with same non-zero exit code).
 * 2. Consecutive identical failing calls of any tool (edit, apply_patch, web_fetch, MCP, etc.).
 * 3. Consecutive identical redundant `read` calls on the same path/slice.
 * 4. 2-step oscillating failure loops (A -> B -> A -> B -> A -> B).
 */
export class CommandRepeatTracker {
  #lastShellKey: string | undefined;
  #shellCount = 0;
  #lastFailKey: string | undefined;
  #failCount = 0;
  #lastReadKey: string | undefined;
  #readCount = 0;
  readonly #recentSignatures: string[] = [];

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
        };
      }
    } else if (result.ok) {
      this.#lastFailKey = undefined;
      this.#failCount = 0;
    }

    // Track 2-step oscillating loops containing at least one failure (A, B, A, B, A, B)
    this.#recentSignatures.push(failSig);
    if (this.#recentSignatures.length > CYCLE_WINDOW) this.#recentSignatures.shift();
    if (
      this.#recentSignatures.length === CYCLE_WINDOW &&
      !result.ok &&
      this.#recentSignatures[0] === this.#recentSignatures[2] &&
      this.#recentSignatures[2] === this.#recentSignatures[4] &&
      this.#recentSignatures[1] === this.#recentSignatures[3] &&
      this.#recentSignatures[3] === this.#recentSignatures[5] &&
      this.#recentSignatures[0] !== this.#recentSignatures[1]
    ) {
      this.#recentSignatures.length = 0;
      return {
        kind: "oscillating_cycle",
        count: 3,
        exitCode: 1,
        notice: `<system-reminder>Detected a repeating 2-step failure loop across recent tool calls. Pause, reconsider the assumptions behind your last edit/command, and try a different strategy.</system-reminder>`,
      };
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
