import { formatDiagnosticDelta } from "../../tools/diagnostics/types";
import type { GoalState } from "../goal/state";
import { shouldContinue } from "../goal/state";
import { deliverSkills } from "../skills/delivery";
import type { Message, ToolCall, ToolResult, Usage } from "../types";
import {
  collectWorkspaceDiff,
  formatCriticFeedback,
  runDiffCritic,
  runStageZeroCheck,
} from "./diff-critic";
import { mutatedPaths } from "./run-guards";
import { toolMessage } from "./tool-message";
import {
  blockGoal,
  continueGoalMessage,
  goalProgressed,
  pushSyntheticNotice,
  type TurnContinuations,
} from "./turn";
import type { LoopOptions, LoopResult } from "./types";

const FILE_MUTATION_TOOLS = new Set([
  "edit",
  "write",
  "apply_patch",
  "notebook_edit",
  "batch_exec",
]);
const CHECK_TOOLS = new Set(["bash", "terminal"]);

const INTERRUPTED_TOOL_RESULT: ToolResult = {
  ok: false,
  output: "",
  error: "Tool call was interrupted before completion.",
  data: { errorKind: "aborted", aborted: true },
};

/** Pair any unfulfilled tool calls on the newest assistant turn so RAM history stays valid. */
export function settleUnfulfilledToolCalls(
  messages: Message[],
  toolCalls: readonly ToolCall[],
  results?: readonly ToolResult[],
): void {
  if (toolCalls.length === 0) return;
  const fulfilled = new Set<string>();
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const msg = messages[i];
    if (msg?.role === "tool") fulfilled.add(msg.toolCallId);
    else if (msg?.role === "assistant") break;
  }
  for (let i = 0; i < toolCalls.length; i += 1) {
    const call = toolCalls[i];
    if (!call || fulfilled.has(call.id)) continue;
    messages.push(toolMessage(call, results?.[i] ?? INTERRUPTED_TOOL_RESULT));
  }
}

export function formatTurnMeter(
  usage: Usage,
  window: number,
  startedAt: number,
  turn: number,
): string {
  const cachePct = usage.input > 0 ? Math.round((usage.cached / usage.input) * 100) : 0;
  const elapsedSec = Math.max(1, Math.round((Date.now() - startedAt) / 1_000));
  const usedK = (usage.input / 1_000).toFixed(1);
  const winK = Math.round(window / 1_000);
  return `[meter: ctx ${usedK}k/${winK}k | cache ${cachePct}% | ${elapsedSec}s | step ${turn}]`;
}

export async function pushBetweenTurnNotices(
  messages: Message[],
  options: LoopOptions,
  turns: number,
): Promise<void> {
  // Before compaction, so a large skill counts toward the context it is about to occupy.
  await deliverSkills(messages, options);
  if (turns <= 0) return;
  // Only a session that can edit files has to know that they changed under it.
  const edits = ["edit", "write", "apply_patch"].some((name) => options.tools.get(name));
  if (edits && options.toolContext.reads) {
    const externalChanges = await options.toolContext.reads.detectExternalChanges();
    if (externalChanges.length > 0) {
      const list = externalChanges.map((item) => `- ${item.path} (${item.status})`).join("\n");
      pushSyntheticNotice(
        messages,
        `<system-reminder>\nThe following tracked files changed on disk outside your tool edits. Re-read them before editing:\n${list}\n</system-reminder>`,
        options,
      );
    }
  }
  const asyncDiag = options.toolContext.diagnostics?.drainPendingDiagnostics?.() ?? [];
  if (asyncDiag.length > 0) {
    const formatted = formatDiagnosticDelta(options.toolContext.cwd, asyncDiag);
    if (formatted) {
      pushSyntheticNotice(
        messages,
        `<system-reminder>\nBackground language-server diagnostics after recent edits:\n${formatted}\n</system-reminder>`,
        options,
      );
    }
  }
}

export class CompletionVerifier {
  #hasAnyMutation = false;
  #mutatedSinceCheck = false;
  #lastCheckPassed = false;
  #lastCheckSummary: string | undefined;
  #criticRepairUsed = false;

  observe(call: ToolCall, result: ToolResult): boolean {
    let mutated = false;
    if (result.ok && FILE_MUTATION_TOOLS.has(call.name) && mutatedPaths(call, result).length > 0) {
      this.#hasAnyMutation = true;
      this.#mutatedSinceCheck = true;
      mutated = true;
    }
    if (CHECK_TOOLS.has(call.name)) {
      this.#mutatedSinceCheck = false;
      this.#lastCheckPassed = result.ok;
      this.#lastCheckSummary = `${call.name} (${result.ok ? "ok" : "failed"}): ${result.output.slice(-1_200)}`;
    }
    return mutated;
  }

  async verify(prompt: string, options: LoopOptions): Promise<string | undefined> {
    if (!options.critic || !this.#hasAnyMutation || this.#criticRepairUsed) return undefined;
    if (options.signal.aborted || options.stopSignal?.aborted) return undefined;
    if (this.#mutatedSinceCheck && options.shadowCheckCommand) {
      const check = await runStageZeroCheck(
        options.toolContext.cwd,
        options.shadowCheckCommand,
        options.signal,
      );
      this.#mutatedSinceCheck = false;
      options.emit({ type: "verification.finished", exitCode: check.exitCode });
      this.#lastCheckPassed = check.ok;
      this.#lastCheckSummary = `Stage 0 auto-check (${options.shadowCheckCommand}) exited ${check.exitCode}:\n${check.output}`;
      if (!check.ok) {
        this.#criticRepairUsed = true;
        return `<system-reminder>\nAutomatic verification (${options.shadowCheckCommand}) failed with exit code ${check.exitCode}:\n${check.output}\nFix the failures and re-verify.\n</system-reminder>`;
      }
    }
    const diff = await collectWorkspaceDiff(options.toolContext.cwd, options.signal);
    const verdict = await runDiffCritic({
      provider: options.provider,
      taskPrompt: options.originalPrompt ?? prompt,
      diff,
      lastCheckPassed: this.#lastCheckPassed,
      lastCheckSummary: this.#lastCheckSummary,
      signal: options.signal,
    });
    if (verdict.verdict === "FAIL") {
      this.#criticRepairUsed = true;
      return formatCriticFeedback(verdict);
    }
    return undefined;
  }
}

export function evaluateGoalStep(
  goal: GoalState,
  progressBefore: ReturnType<typeof import("./turn").goalProgress>,
  messageContent: string,
  messages: Message[],
  continuations: TurnContinuations,
  options: LoopOptions,
  turns: number,
  usage: Usage,
  lastText: string,
): { action: "continue" } | { action: "return"; result: LoopResult } | { action: "none" } {
  const decision = shouldContinue(goal, { text: messageContent });
  if (decision.action === "continue") {
    const progressed = goalProgressed(goal, progressBefore, false);
    if (continuations.noteGoalProgress(progressed)) {
      blockGoal(goal, "goal made no progress across repeated turns");
      options.emit({ type: "turn.finished", turn: turns, reason: "goal_no_progress" });
      return {
        action: "return",
        result: { stopReason: "end", summary: lastText, turns, usage, lastText, messages },
      };
    }
    pushSyntheticNotice(messages, continueGoalMessage(goal), options);
    options.emit({ type: "turn.finished", turn: turns, reason: "continue_goal" });
    return { action: "continue" };
  }
  if (decision.action === "blocked") {
    blockGoal(goal, decision.reason);
    options.emit({ type: "turn.finished", turn: turns, reason: "goal_blocked" });
    return {
      action: "return",
      result: { stopReason: "end", summary: lastText, turns, usage, lastText, messages },
    };
  }
  if (decision.action === "finish" && goal.hasCriteria()) {
    goal.markMet("all acceptance criteria have evidence");
    options.emit({ type: "turn.finished", turn: turns, reason: "goal_met" });
    return {
      action: "return",
      result: {
        stopReason: "done",
        summary: lastText,
        turns,
        usage,
        done: { summary: lastText, evidence: [...goal.evidence] },
        lastText,
        messages,
      },
    };
  }
  return { action: "none" };
}

export function formatBlockedPageReport(blocked: {
  summary: string;
  evidence: readonly string[];
  next: string;
}): string {
  return [
    "# Logical page blocked",
    blocked.summary,
    "## Evidence",
    ...blocked.evidence.map((item) => `- ${item}`),
    "## Next step",
    blocked.next,
  ].join("\n\n");
}
