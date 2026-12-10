import pageCompletionRequired from "../../../prompts/loop/continue-page.md" with { type: "text" };
import { formatDiagnosticDelta } from "../../tools/diagnostics/types";
import { parseCompletionSignal } from "../goal/completion";
import { shouldContinue } from "../goal/state";
import { deliverModules } from "../modules/delivery";
import { PageRuntime } from "../pages/runtime";
import type { Message, ToolCall, ToolResult, Usage } from "../types";
import { compactContextIfNeeded } from "./context";
import {
  collectWorkspaceDiff,
  formatCriticFeedback,
  runDiffCritic,
  runStageZeroCheck,
} from "./diff-critic";
import { runInContextCompaction, runInContextRewind } from "./page-compact";
import { mutatedPaths, RunGuards } from "./run-guards";
import { ShadowVerifier } from "./shadow-verify";
import { deliverToolMedia } from "./tool-media";
import { toolMessage } from "./tool-message";
import { executeCalls } from "./tools";
import { settleTruncatedCalls } from "./truncated-calls";
import {
  blockGoal,
  CONTINUE_EMPTY,
  CONTINUE_LENGTH,
  CONTINUE_PROTOCOL,
  continueGoalMessage,
  doneFromToolResult,
  goalProgress,
  goalProgressed,
  goalTodosOf,
  handleRepetitionLoop,
  markGoalDone,
  parseTurnCompletion,
  publishPageResult,
  pushSyntheticNotice,
  streamWithRetry,
  TurnContinuations,
  takeSteering,
} from "./turn";
import type { LoopOptions, LoopResult } from "./types";

const PAGE_COMPLETION_REQUIRED = pageCompletionRequired.trim();
const FILE_MUTATION_TOOLS = new Set(["edit", "write", "apply_patch", "batch_exec"]);
const CHECK_TOOLS = new Set(["bash", "terminal"]);

const INTERRUPTED_TOOL_RESULT: ToolResult = {
  ok: false,
  output: "",
  error: "Tool call was interrupted before completion.",
  data: { errorKind: "aborted", aborted: true },
};

/** Pair any unfulfilled tool calls on the newest assistant turn so RAM history stays valid. */
function settleUnfulfilledToolCalls(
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

function formatTurnMeter(usage: Usage, window: number, startedAt: number, turn: number): string {
  const cachePct = usage.input > 0 ? Math.round((usage.cached / usage.input) * 100) : 0;
  const elapsedSec = Math.max(1, Math.round((Date.now() - startedAt) / 1_000));
  const usedK = (usage.input / 1_000).toFixed(1);
  const winK = Math.round(window / 1_000);
  return `[meter: ctx ${usedK}k/${winK}k | cache ${cachePct}% | ${elapsedSec}s | step ${turn}]`;
}

export async function runLoop(prompt: string, options: LoopOptions): Promise<LoopResult> {
  const messages: Message[] = options.messages ?? [];
  options = { ...options, tools: options.tools.forSession(messages) };
  messages.push({
    role: "user",
    content: prompt,
    ...(options.syntheticPrompt ? { synthetic: true } : {}),
    ...(options.userSource === undefined ? {} : { memorySource: options.userSource }),
    ...(options.language
      ? { workingLanguage: "en" as const, sourceLanguage: options.language.language }
      : {}),
    ...(options.attachments && options.attachments.length > 0
      ? { images: options.attachments }
      : {}),
  });
  let usage: Usage = { input: 0, output: 0, cached: 0 };
  let turns = 0;
  let lastText = "";
  let done: LoopResult["done"];
  const startedAt = Date.now();
  const continuations = new TurnContinuations();
  const guards = new RunGuards(options);
  const goal = options.goal;
  const shadowVerifier = options.shadowCheckCommand
    ? new ShadowVerifier({
        cwd: options.toolContext.cwd,
        command: options.shadowCheckCommand,
        signal: options.signal,
      })
    : undefined;
  let hasAnyMutation = false;
  let mutatedSinceCheck = false;
  let lastCheckPassed = false;
  let lastCheckSummary: string | undefined;
  let criticRepairUsed = false;

  const pages =
    options.role === "worker" && options.tools.get("context")
      ? new PageRuntime(
          messages,
          options.pageWriter?.archive,
          new Set(
            options.tools
              .list()
              .filter((tool) => !tool.mutating)
              .map((tool) => tool.name),
          ),
        )
      : undefined;
  const execution = pages
    ? { ...options, toolContext: { ...options.toolContext, contextPages: pages } }
    : options;

  async function runCompletionVerification(): Promise<string | undefined> {
    if (!options.critic || !hasAnyMutation || criticRepairUsed) return undefined;
    if (options.signal.aborted || options.stopSignal?.aborted) return undefined;
    if (mutatedSinceCheck && options.shadowCheckCommand) {
      const check = await runStageZeroCheck(
        options.toolContext.cwd,
        options.shadowCheckCommand,
        options.signal,
      );
      mutatedSinceCheck = false;
      lastCheckPassed = check.ok;
      lastCheckSummary = `Stage 0 auto-check (${options.shadowCheckCommand}) exited ${check.exitCode}:\n${check.output}`;
      if (!check.ok) {
        criticRepairUsed = true;
        return `<system-reminder>\nAutomatic verification (${options.shadowCheckCommand}) failed with exit code ${check.exitCode}:\n${check.output}\nFix the failures and re-verify.\n</system-reminder>`;
      }
    }
    const diff = await collectWorkspaceDiff(options.toolContext.cwd, options.signal);
    const verdict = await runDiffCritic({
      provider: options.provider,
      taskPrompt: options.originalPrompt ?? prompt,
      diff,
      lastCheckPassed,
      lastCheckSummary,
      signal: options.signal,
    });
    if (verdict.verdict === "FAIL") {
      criticRepairUsed = true;
      return formatCriticFeedback(verdict);
    }
    return undefined;
  }

  try {
    while (options.maxTurns === 0 || turns < options.maxTurns) {
      if (options.signal.aborted || options.stopSignal?.aborted) {
        return { stopReason: "stopped", summary: lastText, turns, usage, lastText, messages };
      }

      const limit = options.budgetExhausted?.();
      if (limit !== undefined) {
        return { stopReason: "budget", summary: limit, turns, usage, lastText, messages };
      }

      if (goal?.status === "active") {
        if (goal.isBudgetExhausted()) {
          goal.markBlocked("goal budget is exhausted");
          return { stopReason: "end", summary: lastText, turns, usage, lastText, messages };
        }
        goal.start();
      }

      await takeSteering(messages, options);
      if (options.toolContext.reads && turns > 0) {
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
      if (turns > 0) {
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
      const pendingPage = pages?.pending();
      const pendingResult = pages?.finalResult();
      const checkpoint = await compactContextIfNeeded(
        messages,
        pendingPage
          ? { ...options, takeCompactionRequest: () => ({ reason: "page_checkpoint" }) }
          : options,
      );
      if (pages && pendingPage) {
        if (!checkpoint.compacted) {
          throw new Error(`Logical page checkpoint failed: ${checkpoint.reason ?? "no checkpoint"}`);
        }
        pages.checkpointed();
        const completed = publishPageResult(pendingResult, messages, options);
        if (completed) {
          return {
            stopReason: "done",
            summary: completed.summary,
            turns,
            usage,
            done: completed,
            lastText: completed.summary,
            messages,
          };
        }
      }
      await deliverModules(messages, options);
      if (options.stopSignal?.aborted) {
        return { stopReason: "stopped", summary: lastText, turns, usage, lastText, messages };
      }
      const updatedLimit = options.budgetExhausted?.();
      if (updatedLimit !== undefined) {
        return { stopReason: "budget", summary: updatedLimit, turns, usage, lastText, messages };
      }

      turns += 1;
      options.emit({ type: "turn.started", turn: turns });
      const progressBefore = goal ? goalProgress(goal) : undefined;

      const streamed = await streamWithRetry(messages, guards.turnOptions(options, turns), usage);
      usage = streamed.usage;
      if (streamed.stopReason === "repetition_loop") {
        const outcome = handleRepetitionLoop(streamed, messages, continuations, options, turns);
        if (outcome.recover) continue;
        return { stopReason: "end", summary: outcome.summary, turns, usage, lastText, messages };
      }
      const message = streamed.message;
      const completion =
        options.responseFormat === "structured" || options.responseFormat === "plain"
          ? undefined
          : parseTurnCompletion(message, streamed.stopReason);
      const completionIssue = completion?.complete ? options.completionGuard?.() : undefined;
      const acceptedCompletion =
        completion?.complete &&
        !completionIssue &&
        (goal?.remainingCriteria().length ?? 0) === 0 &&
        (!pages || pages.canFinish());
      const display = completionIssue
        ? ""
        : acceptedCompletion && completion
          ? completion.text || completion.summary
          : message.content;
      if (completionIssue) {
        if (options.role === "talker") {
          message.content = completionIssue;
        }
        options.emit({ type: "message.reset", reason: "completion_deferred" });
      }
      if (acceptedCompletion && completion) {
        done = { summary: completion.summary || display, evidence: [] };
        markGoalDone(goal, done);
      }
      messages.push(message);
      const localized = streamed.display && parseCompletionSignal(streamed.display.text);
      options.emit({
        type: "message.finished",
        text: display,
        reasoning: message.reasoning,
        toolCalls: message.toolCalls,
        ...(streamed.display && !completionIssue
          ? {
              display: {
                text:
                  acceptedCompletion && localized
                    ? localized.text || localized.summary
                    : streamed.display.text,
                reasoning: streamed.display.reasoning,
                ...(acceptedCompletion && localized ? { summary: localized.summary } : {}),
              },
            }
          : {}),
        ...(message.providerData === undefined ? {} : { providerData: message.providerData }),
        ...(acceptedCompletion && completion ? { summary: completion.summary, complete: true } : {}),
      });

      if (options.signal.aborted) {
        streamed.speculative?.cancelAll();
        settleUnfulfilledToolCalls(messages, message.toolCalls);
        return { stopReason: "stopped", summary: lastText, turns, usage, lastText, messages };
      }

      if (message.toolCalls.length > 0 && streamed.stopReason !== "max_tokens") {
        lastText = message.content;
        continuations.resetForToolUse();

        const results: ToolResult[] = [];
        let sawTodoChange = false;
        let sawBatchMutation = false;
        try {
          await executeCalls(
            message.toolCalls,
            { ...execution, speculative: streamed.speculative, shadowVerifier },
            options.emit,
            results,
          );

          for (let index = 0; index < message.toolCalls.length; index += 1) {
            const call = message.toolCalls[index];
            const result = results[index];
            if (!call || !result) continue;
            let observed = await guards.observe(call, result);
            if (options.turnMeter && index === message.toolCalls.length - 1) {
              const meter = formatTurnMeter(usage, options.contextWindow, startedAt, turns);
              observed = {
                ...observed,
                notice: observed.notice ? `${observed.notice}\n${meter}` : meter,
              };
            }
            messages.push(toolMessage(call, observed));

            if (
              result.ok &&
              FILE_MUTATION_TOOLS.has(call.name) &&
              mutatedPaths(call, result).length > 0
            ) {
              hasAnyMutation = true;
              mutatedSinceCheck = true;
              sawBatchMutation = true;
            }
            if (CHECK_TOOLS.has(call.name)) {
              mutatedSinceCheck = false;
              lastCheckPassed = result.ok;
              lastCheckSummary = `${call.name} (${result.ok ? "ok" : "failed"}): ${result.output.slice(-1_200)}`;
            }

            const todos = goalTodosOf(result.data);
            if (todos) {
              goal?.applyTodos(todos);
              sawTodoChange = true;
            }

            const toolDone = doneFromToolResult(result);
            if (toolDone) {
              done = toolDone;
              markGoalDone(goal, toolDone);
            }
          }
        } finally {
          settleUnfulfilledToolCalls(messages, message.toolCalls, results);
        }

        if (sawBatchMutation && !done) shadowVerifier?.onMutation();

        await deliverToolMedia(messages, message.toolCalls, results, options);
        const blocked = pages?.blocked();
        const inContextCompacted = pages
          ? (await runInContextCompaction(messages, message.toolCalls, results, options, pages)) ||
            (await runInContextRewind(messages, results, options, pages))
          : false;
        const pendingBeforeCheckpoint = !inContextCompacted && pages?.pending();
        if (pendingBeforeCheckpoint && pages) {
          const compacted = await compactContextIfNeeded(messages, {
            ...options,
            takeCompactionRequest: () => ({ reason: "page_checkpoint" }),
          });
          if (!compacted.compacted) {
            throw new Error(
              `Logical page checkpoint failed: ${compacted.reason ?? "no checkpoint"}`,
            );
          }
          pages.checkpointed();
        }
        const finalResult =
          pendingBeforeCheckpoint || sawTodoChange || results.some((r) => r.ok)
            ? pages?.finalResult()
            : undefined;
        const completed =
          finalResult && (!pages || pages.canFinish())
            ? publishPageResult(finalResult, messages, options)
            : undefined;
        if (completed) {
          done = completed;
          lastText = completed.summary;
        }
        if (options.stopSignal?.aborted) {
          options.emit({ type: "turn.finished", turn: turns, reason: "stopped" });
          return { stopReason: "stopped", summary: lastText, turns, usage, lastText, messages };
        }

        if (blocked) {
          const report = [
            "# Logical page blocked",
            blocked.summary,
            "## Evidence",
            ...blocked.evidence.map((item) => `- ${item}`),
            "## Next step",
            blocked.next,
          ].join("\n\n");
          blockGoal(goal, blocked.summary);
          options.emit({ type: "turn.finished", turn: turns, reason: "page_blocked" });
          return { stopReason: "end", summary: report, turns, usage, lastText: report, messages };
        }

        if (done) {
          const reviewFeedback = await runCompletionVerification();
          if (reviewFeedback) {
            done = undefined;
            pushSyntheticNotice(messages, reviewFeedback, options);
            options.emit({ type: "turn.finished", turn: turns, reason: "critic_repair" });
            continue;
          }
          options.emit({ type: "turn.finished", turn: turns, reason: "done" });
          break;
        }

        if (goal && sawTodoChange) {
          const decision = shouldContinue(goal, { text: message.content });
          if (decision.action === "blocked") {
            blockGoal(goal, decision.reason);
            options.emit({ type: "turn.finished", turn: turns, reason: "goal_blocked" });
            return { stopReason: "end", summary: lastText, turns, usage, lastText, messages };
          }
          if (decision.action === "continue") {
            continuations.noteGoalContinuation();
            pushSyntheticNotice(messages, continueGoalMessage(goal), options);
            options.emit({ type: "turn.finished", turn: turns, reason: "continue_goal" });
            continue;
          }
        }

        options.emit({ type: "turn.finished", turn: turns, reason: "tool_use" });
        if (options.signal.aborted) {
          return { stopReason: "stopped", summary: lastText, turns, usage, lastText, messages };
        }
        continue;
      }

      if (message.toolCalls.length > 0 && streamed.stopReason === "max_tokens") {
        let next: "continue" | "stopped" | "end";
        try {
          next = await settleTruncatedCalls(
            message.toolCalls,
            streamed.speculative,
            execution,
            options,
            messages,
            continuations,
            turns,
            (call, result) => guards.observe(call, result),
          );
        } finally {
          settleUnfulfilledToolCalls(messages, message.toolCalls);
        }
        if (next === "continue") continue;
        return { stopReason: next, summary: lastText, turns, usage, lastText, messages };
      }

      const visible = display.trim().length > 0;
      const hasOutput = visible;
      if (visible) lastText = display;
      if (completionIssue) {
        if (options.role === "worker" && continuations.takePageIncomplete()) {
          pushSyntheticNotice(messages, completionIssue, options);
          options.emit({ type: "turn.finished", turn: turns, reason: "completion_deferred" });
          continue;
        }
        options.emit({ type: "turn.finished", turn: turns, reason: "completion_deferred" });
        return { stopReason: "end", summary: "", turns, usage, lastText, messages };
      }

      if (options.stopSignal?.aborted) {
        options.emit({ type: "turn.finished", turn: turns, reason: "stopped" });
        return { stopReason: "stopped", summary: lastText, turns, usage, lastText, messages };
      }

      if (continuations.takeLength(streamed.stopReason, options.continuations)) {
        pushSyntheticNotice(messages, CONTINUE_LENGTH, options);
        options.emit({ type: "turn.finished", turn: turns, reason: "continue_length" });
        continue;
      }

      if (
        streamed.stopReason !== "max_tokens" &&
        continuations.takeEmpty(hasOutput, options.continuations)
      ) {
        pushSyntheticNotice(messages, CONTINUE_EMPTY, options);
        options.emit({ type: "turn.finished", turn: turns, reason: "continue_empty" });
        continue;
      }

      if (pages && !pages.canFinish()) {
        if (!continuations.takePageIncomplete()) {
          options.emit({ type: "turn.finished", turn: turns, reason: "end" });
          return { stopReason: "end", summary: lastText, turns, usage, lastText, messages };
        }
        pushSyntheticNotice(messages, PAGE_COMPLETION_REQUIRED, options);
        options.emit({ type: "turn.finished", turn: turns, reason: "page_incomplete" });
        continue;
      }

      if (done) {
        const reviewFeedback = await runCompletionVerification();
        if (reviewFeedback) {
          done = undefined;
          pushSyntheticNotice(messages, reviewFeedback, options);
          options.emit({ type: "turn.finished", turn: turns, reason: "critic_repair" });
          continue;
        }
        options.emit({ type: "turn.finished", turn: turns, reason: "done" });
        return {
          stopReason: "done",
          summary: done.summary,
          turns,
          usage,
          done,
          lastText,
          messages,
        };
      }

      if (goal && progressBefore) {
        const decision = shouldContinue(goal, { text: message.content });
        if (decision.action === "continue") {
          const progressed = goalProgressed(goal, progressBefore, false);
          if (continuations.noteGoalProgress(progressed)) {
            blockGoal(goal, "goal made no progress across repeated turns");
            options.emit({ type: "turn.finished", turn: turns, reason: "goal_no_progress" });
            return { stopReason: "end", summary: lastText, turns, usage, lastText, messages };
          }
          pushSyntheticNotice(messages, continueGoalMessage(goal), options);
          options.emit({ type: "turn.finished", turn: turns, reason: "continue_goal" });
          continue;
        }
        if (decision.action === "blocked") {
          blockGoal(goal, decision.reason);
          options.emit({ type: "turn.finished", turn: turns, reason: "goal_blocked" });
          return { stopReason: "end", summary: lastText, turns, usage, lastText, messages };
        }
        if (decision.action === "finish" && goal.hasCriteria()) {
          goal.markMet("all acceptance criteria have evidence");
          options.emit({ type: "turn.finished", turn: turns, reason: "goal_met" });
          return {
            stopReason: "done",
            summary: lastText,
            turns,
            usage,
            done: { summary: lastText, evidence: [...goal.evidence] },
            lastText,
            messages,
          };
        }
      }

      if (
        options.responseFormat !== "structured" &&
        options.responseFormat !== "conversation" &&
        options.responseFormat !== "plain" &&
        continuations.takeProtocol()
      ) {
        pushSyntheticNotice(messages, CONTINUE_PROTOCOL, options);
        options.emit({ type: "turn.finished", turn: turns, reason: "continue_protocol" });
        continue;
      }

      if (
        (options.maxTurns === 0 || turns < options.maxTurns) &&
        (await takeSteering(messages, options))
      ) {
        options.emit({ type: "turn.finished", turn: turns, reason: "steer" });
        continue;
      }

      const endReview = await runCompletionVerification();
      if (endReview) {
        pushSyntheticNotice(messages, endReview, options);
        options.emit({ type: "turn.finished", turn: turns, reason: "critic_repair" });
        continue;
      }

      options.emit({ type: "turn.finished", turn: turns, reason: "end" });
      return {
        stopReason: "end",
        summary: lastText,
        turns,
        usage,
        lastText,
        messages,
      };
    }

    if (goal?.status === "active" && goal.remainingCriteria().length > 0) {
      goal.markBlocked("turn limit reached");
    }

    return {
      stopReason: done ? "done" : "max_turns",
      summary: done?.summary ?? lastText,
      turns,
      usage,
      ...(done ? { done } : {}),
      lastText,
      messages,
    };
  } finally {
    shadowVerifier?.dispose();
  }
}
