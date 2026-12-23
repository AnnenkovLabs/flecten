import { mutatedPaths } from "../loop/run-guards";
import type { LoopEvent } from "../loop/types";
import type { ToolCall, ToolResult } from "../types";

/** Bookkeeping about the work. Ticking a box again is not an answer to an objection. */
const BOOKKEEPING = new Set(["todo", "done", "criterion", "context", "memory"]);
const FILE_TOOLS = new Set(["edit", "write", "apply_patch", "notebook_edit", "batch_exec"]);
const SHELL_TOOLS = new Set(["bash", "terminal"]);
const RECENT_COMMANDS = 8;

/** What a run really did, read from its tool events. */
export class WorkTrace {
  readonly #seen = new Set<number | bigint>();
  readonly #files = new Set<string>();
  #commands: { call: ToolCall; result: ToolResult }[] = [];
  #worked = false;

  observe(event: LoopEvent): void {
    if (event.type !== "tool.finished") return;
    const { call, result } = event;
    if (!BOOKKEEPING.has(call.name)) {
      // The same call with the same outcome teaches nobody anything new.
      const key = Bun.hash(JSON.stringify([call.name, call.args, result.output, result.error]));
      if (!this.#seen.has(key)) this.#worked = true;
      this.#seen.add(key);
    }
    if (result.ok && FILE_TOOLS.has(call.name))
      for (const path of mutatedPaths(call, result)) this.#files.add(path);
    if (SHELL_TOOLS.has(call.name))
      this.#commands = [...this.#commands.slice(1 - RECENT_COMMANDS), { call, result }];
  }

  /** Whether anything new happened since the last call of `expectAnswer`. */
  get worked(): boolean {
    return this.#worked;
  }

  expectAnswer(): void {
    this.#worked = false;
  }

  get files(): string[] {
    return [...this.#files];
  }

  get commands(): readonly { call: ToolCall; result: ToolResult }[] {
    return this.#commands;
  }
}
