import { z } from "zod";
import {
  type ContextMessage,
  type ContextSummary,
  compactMessages,
  createCompactionState,
  estimateTokens,
  PROFILE_4,
  type SummarizeContext,
} from "../../context";
import { HarnessError } from "../../errors";
import { PageRuntime } from "../pages/runtime";
import { continuationPage, type PageSummary, renderContinuation } from "../pages/summary";
import { harnessServices } from "../services/contracts";
import type { Services } from "../services/registry";
import { ServiceMessageSchema } from "../services/validation";
import type { Message } from "../types";
import { eventSchema } from "../types/event-schema";
import { deepCutIndex, halfCutIndex } from "./context-cut";
import { fromContextMessages, toContextMessages } from "./context-messages";
import {
  budgetPageToolOutputs,
  emergencyShrinkMessages,
  microcompactMessages,
  PRUNE_MINIMUM_TOKENS,
  PRUNE_PROTECT_TOKENS,
  type ToolOutputBudgetInput,
  trailingToolBatchStart,
} from "./microcompact";
import { tryWarmCompactionSummary, type WarmSummaryOptions } from "./page-compact";
import { buildWorkingSetRecovery } from "./post-compact";
import {
  calibratedTokenEstimate,
  checkStablePrefix,
  clearProviderContextTokens,
  effectiveWorkingSetLimit,
  estimateContextTokens,
  recordProviderContextTokens,
  refreshStablePrefix,
  resetStablePrefix,
  stablePrefixHash,
} from "./prefix-guard";
import type { LoopOptions } from "./types";

export {
  effectiveWorkingSetLimit,
  recordProviderContextTokens,
  resetStablePrefix,
  stablePrefixHash,
};

const budgetedToolMessages = new WeakSet<Message>();
export type ToolOutputBudgetContext = ToolOutputBudgetInput;

export function applyToolOutputBudgets(
  messages: Message[],
  context: ToolOutputBudgetContext,
): Promise<number> {
  return budgetPageToolOutputs(messages, context, budgetedToolMessages);
}

export interface CompactionRequest {
  focus?: string | undefined;
  /** `page_checkpoint`, `context_overflow_half` (Stage 1), or `context_overflow_deep` (Stage 2). */
  reason?: "page_checkpoint" | "context_overflow_half" | "context_overflow_deep";
  /** Summary already generated in-context on the warm prompt prefix. */
  precomputedSummary?: PageSummary | undefined;
}

export interface CompactionResult {
  compacted: boolean;
  /** Estimated size of the next request after this step. */
  used: number;
  /** Why nothing changed: "nothing_to_compact", "no_reduction" and other breaker codes. */
  reason?: string;
}

/** Share of the window kept verbatim when a single long page has to be cut. */
const DEEP_KEEP_SHARE = 0.25;

/** What compaction needs from the loop; the session also uses it to compact while idle. */
export type CompactionOptions = Pick<
  LoopOptions,
  | "role"
  | "system"
  | "tools"
  | "contextWindow"
  | "workingSetTokens"
  | "reserveTokens"
  | "compactionState"
  | "pageWriter"
  | "takeCompactionRequest"
  | "signal"
  | "emit"
  | "hooks"
  | "language"
> &
  Partial<Pick<LoopOptions, "provider" | "systemParts" | "maxTokens" | "reasoning" | "variant">> & {
    toolContext: {
      logDir: string;
      cwd?: string;
      sessionId?: string;
      inspectImage?: LoopOptions["toolContext"]["inspectImage"];
      reads?: import("../../tools/util/read-tracker").ReadTracker;
      services?: Services | undefined;
      sandbox?: import("../../security/sandbox").SandboxPolicy | undefined;
      permissions?: import("../../security/permissions").PermissionEngine | undefined;
      secrets?: readonly string[] | undefined;
      providerProtection?: import("../../tools/types").ToolContext["providerProtection"];
    };
  };

/** Estimated size of the next request: system prompt, tool schemas and history. */
export function contextEstimate(
  system: string,
  messages: Message[],
  tools: LoopOptions["tools"],
): number {
  const toolTokens = estimateTokens(JSON.stringify(tools.specs()), PROFILE_4).tokens;
  return estimateContextTokens(system, toContextMessages(messages), toolTokens);
}

function emitUsage(options: CompactionOptions, used: number): void {
  options.emit({
    type: "context.usage",
    used,
    window: options.contextWindow,
    reserve: options.reserveTokens,
    source: "estimate",
  });
}

function recalibrateContext(
  messages: Message[],
  system: string,
  toolTokens: number,
  options: CompactionOptions,
  toolsKey: string,
): number {
  resetStablePrefix(messages);
  clearProviderContextTokens(messages);
  checkStablePrefix(messages, system, options.emit, toolsKey);
  return estimateContextTokens(system, toContextMessages(messages), toolTokens);
}

/**
 * Compaction ladder from docs/ARCHITECTURE.md section 7:
 * 1. budget each tool result, 2. trim old tool outputs, 3. compact at the page boundary,
 * 4. cut inside a long page and keep the original request verbatim.
 * The breaker in CompactionState stops automatic compaction after three failures in a row.
 */
export async function compactContextIfNeeded(
  messages: Message[],
  options: CompactionOptions,
): Promise<CompactionResult> {
  if (!options.toolContext.services?.has(harnessServices.compact))
    return defaultCompaction(messages, options);
  const result = await options.toolContext.services.invoke(
    harnessServices.compact,
    defaultCompaction,
    messages,
    {
      ...options,
      emit: (event) => {
        eventSchema.parse({ ...event, sessionId: options.toolContext.sessionId ?? "idle" });
        options.emit(event);
      },
    },
  );
  z.array(ServiceMessageSchema).parse(messages);
  z.object({
    compacted: z.boolean(),
    used: z.number().nonnegative(),
    reason: z.string().optional(),
  }).parse(result);
  return result;
}

async function defaultCompaction(
  messages: Message[],
  options: CompactionOptions,
): Promise<CompactionResult> {
  const system = options.system ?? "";
  const specs = options.tools.specs();
  const toolsKey = JSON.stringify(specs.filter((tool) => !tool.name.startsWith("mcp_")));
  checkStablePrefix(messages, system, options.emit, toolsKey);

  const toolTokens = estimateTokens(JSON.stringify(specs), PROFILE_4).tokens;
  const used = estimateContextTokens(system, toContextMessages(messages), toolTokens);
  const apiLimit = options.contextWindow - options.reserveTokens;
  const limit = effectiveWorkingSetLimit(
    options.contextWindow,
    options.reserveTokens,
    options.workingSetTokens,
  );
  const fixedTokens = estimateTokens(system, PROFILE_4).tokens + toolTokens;
  if (!Number.isFinite(limit) || limit <= fixedTokens)
    throw new HarnessError(
      "context_overflow",
      "Role working set cannot fit its system prompt and tool schemas",
    );
  const batchStart = trailingToolBatchStart(messages);
  let unbudgetedTokens = 0;
  let unbudgetedCount = 0;
  for (let i = batchStart; i < messages.length; i += 1) {
    const msg = messages[i];
    if (msg?.role === "tool" && !budgetedToolMessages.has(msg)) {
      unbudgetedTokens += estimateTokens(msg.content, PROFILE_4).tokens;
      unbudgetedCount += 1;
    }
  }
  const trimmedBudgets = await applyToolOutputBudgets(messages, {
    contextWindow: limit + options.reserveTokens,
    reserveTokens: options.reserveTokens,
    usedTokens: Math.max(0, used - unbudgetedTokens),
    ...(unbudgetedCount > 0 ? { pendingCalls: unbudgetedCount } : {}),
    logDir: options.toolContext.logDir,
  });
  if (trimmedBudgets > 0) refreshStablePrefix(messages, system, toolsKey);

  const charEstimate = estimateContextTokens(system, toContextMessages(messages), toolTokens);
  let estimate = calibratedTokenEstimate(messages, charEstimate);
  const request = options.takeCompactionRequest?.();
  const isHalfOverflow = request?.reason === "context_overflow_half";
  const isDeepOverflow = request?.reason === "context_overflow_deep";
  const isOverflow = isHalfOverflow || isDeepOverflow;
  let microChanged = false;
  if ((!request || isOverflow) && (isOverflow || estimate > limit * 0.8)) {
    const emergency = isOverflow || estimate > limit;
    const minTokens = isOverflow ? 0 : Math.min(PRUNE_MINIMUM_TOKENS, Math.floor(limit * 0.15));
    const microOptions = emergency
      ? {
          mode: "emergency" as const,
          offloadImages: true,
          protectTokens: Math.min(PRUNE_PROTECT_TOKENS, Math.floor(limit * 0.25)),
          minimumTokens: minTokens,
          ...(isDeepOverflow ? { keepRecentTools: 2 } : {}),
        }
      : { mode: "proactive" as const, offloadImages: false };
    // Only mutate in-place if microcompact alone avoids full compaction with headroom;
    // otherwise keep the warm KV-cache prefix intact for tryWarmCompactionSummary.
    const shouldMicro =
      isOverflow || estimate <= limit
        ? true
        : await microcompactMessages(messages, options.toolContext.logDir, {
            ...microOptions,
            dryRun: true,
          }).then(
            (plan) =>
              plan.reclaimableTokens > 0 &&
              plan.reclaimableTokens >= minTokens &&
              estimate - plan.reclaimableTokens <= limit,
          );
    if (shouldMicro) {
      const micro = await microcompactMessages(messages, options.toolContext.logDir, microOptions);
      if (micro.prunedTools > 0 || micro.offloadedImages > 0) {
        microChanged = true;
        if (micro.prunedTools > 0) options.toolContext.reads?.clearShownRanges();
        estimate = recalibrateContext(messages, system, toolTokens, options, toolsKey);
      }
    }
  }
  if (!request && (estimate <= limit || (messages.length <= 1 && estimate <= apiLimit))) {
    emitUsage(options, estimate);
    return { compacted: false, used: estimate };
  }

  const contextMessages = toContextMessages(messages);
  const writer = options.pageWriter;
  const focus =
    request?.focus && options.language
      ? await options.language.input(request.focus)
      : request?.focus;
  let contextSummary: ContextSummary | undefined;
  const summaryContext = (
    old: readonly ContextMessage[],
    context: SummarizeContext,
  ): SummarizeContext => {
    const activePage = new PageRuntime(messages.slice(0, old.length)).active();
    return {
      ...context,
      activeMcpTools: options.tools.activeMcpTools(),
      ...(activePage ? { activePage } : {}),
    };
  };
  const precomputed = request?.precomputedSummary;
  const canTryWarmSummary =
    writer !== undefined &&
    options.provider !== undefined &&
    !precomputed &&
    !isDeepOverflow &&
    request?.reason !== "page_checkpoint" &&
    estimate < apiLimit;
  let usedWriter = false;
  const summarize = writer
    ? async (old: readonly ContextMessage[], context: SummarizeContext) => {
        usedWriter = false;
        const warmSummary = canTryWarmSummary
          ? await tryWarmCompactionSummary(
              messages.slice(0, old.length),
              options as WarmSummaryOptions,
              focus,
              writer.memoryCheckpoint,
            )
          : undefined;
        if (canTryWarmSummary && !warmSummary) {
          contextSummary = continuationPage(old, summaryContext(old, context));
          return renderContinuation(contextSummary);
        }
        usedWriter = true;
        return writer.write(old, summaryContext(old, context), focus, warmSummary ?? precomputed);
      }
    : (old: readonly ContextMessage[], context: SummarizeContext) => {
        usedWriter = false;
        contextSummary = continuationPage(old, summaryContext(old, context), precomputed);
        return renderContinuation(contextSummary);
      };
  const deepKeep = Math.max(256, Math.floor(Math.min(limit, estimate) * DEEP_KEEP_SHARE));
  const overflowTargetLimit = isOverflow
    ? Math.min(
        limit,
        Math.max(fixedTokens + 512, Math.floor(estimate * (isDeepOverflow ? 0.45 : 0.7))),
      )
    : limit;
  const overflowPageStart = isHalfOverflow
    ? halfCutIndex(contextMessages)
    : isDeepOverflow
      ? deepCutIndex(contextMessages, deepKeep)
      : undefined;
  const input = {
    system,
    messages: contextMessages,
    budget: overflowTargetLimit + options.reserveTokens - toolTokens - 8,
    reserve: options.reserveTokens,
    summarize,
    signal: options.signal,
    ...(request?.reason === "page_checkpoint"
      ? { pageStart: contextMessages.length, force: true }
      : overflowPageStart !== undefined && overflowPageStart > 0
        ? { pageStart: overflowPageStart, force: true }
        : isOverflow
          ? { force: true }
          : {}),
    ...(estimate > charEstimate && request?.reason !== "page_checkpoint" ? { force: true } : {}),
  };
  // A manual request gets its own breaker: a tiny context that cannot shrink is not a failure,
  // and an open automatic breaker must not block an explicit request.
  const state = request ? createCompactionState() : options.compactionState;
  let outcome = await compactMessages(input, state);
  const tooBig = outcome.ok && estimateWith(outcome, system, toolTokens) > limit;
  if (request?.reason === "page_checkpoint" && tooBig) {
    throw new HarnessError(
      "context_overflow",
      "Logical page summary cannot fit the context window",
    );
  }
  if (
    request?.reason !== "page_checkpoint" &&
    ((outcome.ok && !outcome.compacted) || (tooBig && !isHalfOverflow))
  ) {
    outcome = await compactMessages(
      { ...input, pageStart: deepCutIndex(contextMessages, deepKeep), force: true },
      state,
    );
  }
  const overflowDidNotShrink =
    isOverflow &&
    outcome.ok &&
    outcome.compacted &&
    estimateWith(outcome, system, toolTokens) >= estimate;
  if (!outcome.ok || !outcome.compacted || !outcome.summary || overflowDidNotShrink) {
    if (isOverflow) {
      const targetMsgTokens = Math.max(
        512,
        Math.floor(Math.min(limit - fixedTokens, Math.max(512, estimate - fixedTokens)) * 0.5),
      );
      const shrunk = await emergencyShrinkMessages(
        messages,
        options.toolContext.logDir,
        targetMsgTokens,
      );
      if (shrunk || microChanged) {
        options.toolContext.reads?.clearShownRanges();
        const after = recalibrateContext(messages, system, toolTokens, options, toolsKey);
        emitUsage(options, after);
        return { compacted: true, used: after };
      }
    }
    if (!outcome.ok) {
      if (request && estimate <= limit) {
        emitUsage(options, estimate);
        return { compacted: false, used: estimate, reason: outcome.failure.code };
      }
      throw new HarnessError(
        "context_overflow",
        `Context is full and compaction failed (${outcome.failure.code}): ${outcome.failure.message}`,
      );
    }
    emitUsage(options, estimate);
    return { compacted: false, used: estimate, reason: "nothing_to_compact" };
  }
  const hook = await options.hooks?.run(
    "compact",
    {
      sessionId: options.toolContext.sessionId ?? "idle",
      cwd: options.toolContext.cwd ?? ".",
      compact: {
        summary: outcome.summary,
        reason: request ? "manual" : "auto",
        tokensBefore: estimate,
      },
    },
    options.signal,
  );
  for (const run of hook?.runs ?? []) options.emit({ type: "hook.finished", hook: run });
  if (hook?.blocked) {
    if (estimate > limit)
      throw new HarnessError("context_overflow", hook.reason ?? "Compaction denied by hook");
    emitUsage(options, estimate);
    return { compacted: false, used: estimate, reason: "hook_denied" };
  }
  const priorSnapshot = messages.slice();
  const kept = fromContextMessages(outcome.messages);
  options.toolContext.reads?.clearShownRanges();
  const recoveryCeiling = Math.min(limit, apiLimit);
  const recoveryHeadroom = Math.max(0, recoveryCeiling - estimateWith(outcome, system, toolTokens));
  const recoveryBudget = Math.min(Math.floor(limit * 0.15), recoveryHeadroom);
  const tc = options.toolContext;
  const recovery =
    request?.reason === "page_checkpoint" || recoveryBudget < 256
      ? ""
      : await buildWorkingSetRecovery({
          ...(tc.cwd ? { cwd: tc.cwd } : {}),
          ...(tc.reads ? { reads: tc.reads } : {}),
          ...(tc.sandbox ? { sandbox: tc.sandbox } : {}),
          ...(tc.permissions ? { permissions: tc.permissions } : {}),
          ...(tc.secrets ? { secrets: tc.secrets } : {}),
          ...(tc.providerProtection ? { providerProtection: tc.providerProtection } : {}),
          priorMessages: priorSnapshot,
          budgetTokens: recoveryBudget,
        });
  const summaryText = `${outcome.summary}${recovery}`;
  const page = usedWriter ? writer?.last : undefined;
  contextSummary = page?.contextSummary ?? contextSummary;
  messages.splice(
    0,
    messages.length,
    {
      role: "user",
      content: summaryText,
      ...(contextSummary ? { contextSummary } : {}),
      ...(options.language
        ? { workingLanguage: "en", sourceLanguage: options.language.language }
        : {}),
    },
    ...kept,
  );
  const after = recalibrateContext(messages, system, toolTokens, options, toolsKey);
  const postCompactHook = await options.hooks?.run(
    "postCompact",
    {
      sessionId: tc.sessionId ?? "idle",
      cwd: tc.cwd ?? ".",
      compact: {
        summary: summaryText,
        reason: request ? "manual" : "auto",
        tokensBefore: estimate,
        tokensAfter: after,
      },
    },
    options.signal,
  );
  for (const run of postCompactHook?.runs ?? []) options.emit({ type: "hook.finished", hook: run });
  options.emit({
    type: "context.compacted",
    summary: summaryText,
    ...(options.language ? { displaySummary: await options.language.display(summaryText) } : {}),
    ...(contextSummary ? { contextSummary } : {}),
    pruned: outcome.pruned,
    before: estimate,
    after,
    kept: kept.length,
    ...(page ? { page: page.page, source: page.source } : { source: "deterministic" as const }),
    ...(page?.path ? { path: page.path } : {}),
    ...(request?.focus ? { focus: request.focus } : {}),
  });
  emitUsage(options, after);
  return { compacted: true, used: after };
}

function estimateWith(
  outcome: { readonly messages: readonly ContextMessage[]; readonly summary: string | null },
  system: string,
  toolTokens: number,
): number {
  const summary = outcome.summary ? [{ role: "user" as const, content: outcome.summary }] : [];
  return estimateContextTokens(system, [...summary, ...outcome.messages], toolTokens);
}
