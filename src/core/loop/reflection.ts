import errorsTemplate from "../../../prompts/loop/step-reflection-errors.md" with { type: "text" };
import exploreTemplate from "../../../prompts/loop/step-reflection-explore.md" with {
  type: "text",
};
import type { ToolCall, ToolResult } from "../types";

const EXPLORE_TOOLS = new Set(["read", "grep", "glob", "lsp"]);
const ERROR_THRESHOLD = 2;
const EXPLORE_THRESHOLD = 8;
/** Calls to stay quiet after a reflection, so one rough patch yields one notice. */
const COOLDOWN_CALLS = 4;
const ERRORS = errorsTemplate.trim();
const EXPLORE = exploreTemplate.trim();

/**
 * Live-SWE-agent style post-observation reflection: after a failure streak or a long
 * exploration streak, the next tool result carries a short trailing notice asking the model
 * to name the root cause or batch its search. Notices are appended to the newest result only,
 * so earlier messages and the prompt cache stay untouched.
 */
export class StepReflectionTracker {
  readonly #batchAvailable: boolean;
  #errorStreak = 0;
  #failedTools: string[] = [];
  #exploreStreak = 0;
  #cooldown = 0;

  constructor(options: { batchExecAvailable?: boolean } = {}) {
    this.#batchAvailable = options.batchExecAvailable === true;
  }

  observe(call: ToolCall, result: ToolResult): string | undefined {
    if (this.#cooldown > 0) this.#cooldown -= 1;
    const explore = EXPLORE_TOOLS.has(call.name);
    if (!result.ok) {
      this.#errorStreak += 1;
      this.#failedTools.push(call.name);
      if (!explore) this.#exploreStreak = 0;
      if (this.#errorStreak < ERROR_THRESHOLD || this.#cooldown > 0) return undefined;
      this.#cooldown = COOLDOWN_CALLS;
      const tools = [...new Set(this.#failedTools.slice(-4))].join(", ");
      return ERRORS.replaceAll("{{count}}", String(this.#errorStreak)).replaceAll(
        "{{tools}}",
        tools,
      );
    }
    this.#errorStreak = 0;
    this.#failedTools = [];
    if (!explore) {
      this.#exploreStreak = 0;
      return undefined;
    }
    this.#exploreStreak += 1;
    if (!this.#batchAvailable || this.#cooldown > 0) return undefined;
    if (this.#exploreStreak % EXPLORE_THRESHOLD !== 0) return undefined;
    this.#cooldown = COOLDOWN_CALLS;
    return EXPLORE.replaceAll("{{count}}", String(this.#exploreStreak));
  }
}
