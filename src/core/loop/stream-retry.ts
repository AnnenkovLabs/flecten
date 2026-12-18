import { LimitError } from "../../errors";
import { type OutputIssue, outputIssue } from "../../providers/output-issue";
import type { GoalState } from "../goal/state";
import type { RetryDecision, RetryFailure } from "../goal/types";
import { deliverModules } from "../modules/delivery";
import type { Message, Usage } from "../types";
import { addUsage } from "../types/message";
import { compactContextIfNeeded } from "./context";
import type { OutputRecovery } from "./output-recovery";
import { type StreamedTurn, streamAssistant } from "./stream";
import { blockGoal, pushSyntheticNotice } from "./turn";
import type { LoopEvent, LoopOptions } from "./types";

function budgetAllowsWait(goal: GoalState | undefined, delayMs: number): boolean {
  if (goal?.budget.maxDurationMs === undefined) return true;
  return goal.elapsedMs() + delayMs <= goal.budget.maxDurationMs;
}

function sleep(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal.aborted) {
      reject(signal.reason instanceof Error ? signal.reason : new Error("aborted"));
      return;
    }
    const timer = setTimeout(
      () => {
        signal.removeEventListener("abort", abort);
        resolve();
      },
      Math.max(0, ms),
    );
    const abort = (): void => {
      clearTimeout(timer);
      reject(signal.reason instanceof Error ? signal.reason : new Error("aborted"));
    };
    signal.addEventListener("abort", abort, { once: true });
  });
}

/** Deltas reached the UI, so a retry has to clear the partial answer first. */
function streamed(event: LoopEvent): boolean {
  return (
    event.type === "message.delta" ||
    event.type === "reasoning.delta" ||
    event.type === "tool_call.progress"
  );
}

const LIMIT_OF: Partial<Record<RetryFailure["kind"], LimitError["limit"]>> = {
  rate_limit: "rate",
  quota_5h: "five_hour",
  quota_weekly: "weekly",
  model_quota: "model_quota",
  billing: "billing",
};

/** A limit that ends the run carries its kind and reset time to the UI. */
function finalError(error: unknown, failure: RetryFailure, decision: RetryDecision): unknown {
  const limit = LIMIT_OF[failure.kind];
  if (!limit) return error;
  const resetAt =
    decision.delayMs > 0 && limit !== "billing" ? Date.now() + decision.delayMs : undefined;
  const message = error instanceof Error ? error.message : String(error);
  return new LimitError(message, limit, resetAt, { cause: error });
}

/** Transport backoff and model corrections have independent limits within this turn. */
export async function streamWithRetry(
  messages: Message[],
  options: LoopOptions,
  usage: Usage,
  recovery: OutputRecovery,
): Promise<StreamedTurn | { budget: string; usage: Usage }> {
  let repairs = 0;
  let issue: OutputIssue | undefined;
  let transportAttempts = 0;
  const signal = options.stopSignal
    ? AbortSignal.any([options.signal, options.stopSignal])
    : options.signal;
  for (let attempt = 0; ; attempt++) {
    let partial = false;
    const emit = (event: LoopEvent): void => {
      if (streamed(event)) partial = true;
      if (event.type === "usage") usage = addUsage(usage, event.usage);
      options.emit(event);
    };
    const inbox = options.toolContext.childInbox;
    if (inbox) {
      await inbox.checkpoint(options.signal);
      const incoming = inbox.notices();
      if (incoming) pushSyntheticNotice(messages, incoming, options);
    }
    signal.throwIfAborted();
    const budget = options.budgetExhausted?.();
    if (budget !== undefined) return { budget, usage };
    const repair = recovery.request(messages, options.tools.specs(), issue, repairs);
    const policy = options.retryPolicy;
    try {
      const turn = await streamAssistant(messages, options, usage, emit, repair);
      policy?.recordSuccess();
      return turn;
    } catch (error) {
      if (signal.aborted) throw error;
      const problem = outputIssue(error);
      if (partial && problem) options.emit({ type: "message.reset", reason: problem });
      const limit = options.budgetExhausted?.();
      if (limit !== undefined) return { budget: limit, usage };
      if (options.goal?.isBudgetExhausted()) {
        options.goal.markBlocked("goal budget is exhausted");
        throw error;
      }
      if (problem) {
        if (repairs >= Math.min(2, policy?.maxAttempts ?? 2) || policy?.isOpen()) throw error;
        issue = problem;
        repairs++;
        options.emit({
          type: "provider.retry",
          kind: "model_output",
          attempt: attempt + 1,
          delayMs: 0,
          until: Date.now(),
          reason: problem,
        });
        continue;
      }
      if (!policy) throw error;
      const failure = policy.classify(error);
      const decision = policy.decide(failure, transportAttempts);
      if (!decision.retry) {
        blockGoal(options.goal, `provider retry stopped: ${decision.reason}`);
        throw finalError(error, failure, decision);
      }
      if (!budgetAllowsWait(options.goal, decision.delayMs)) {
        blockGoal(options.goal, "goal budget is exhausted");
        throw finalError(error, failure, decision);
      }
      if (failure.kind === "network" || failure.kind === "server") transportAttempts++;
      if (partial) options.emit({ type: "message.reset", reason: decision.reason });
      options.emit({
        type: "provider.retry",
        kind: decision.kind,
        attempt: attempt + 1,
        delayMs: decision.delayMs,
        until: Date.now() + decision.delayMs,
        reason: decision.reason,
      });
      if (decision.compact) {
        const reason =
          decision.compact === "deep" ? "context_overflow_deep" : "context_overflow_half";
        await compactContextIfNeeded(messages, {
          ...options,
          takeCompactionRequest: () => ({ reason }),
        });
        await deliverModules(messages, options);
      }
      await sleep(decision.delayMs, signal);
    }
  }
}
