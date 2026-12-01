import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import {
  type ContextMessage,
  type ContextSummary,
  compactMessages,
  createCompactionState,
  estimateTokens,
  PROFILE_4,
  pageStartIndex,
  type SummarizeContext,
  toolOutputBudget,
  toolOutputClass,
} from "../../context";
import { HarnessError } from "../../errors";
import { markdownExcerpt } from "../../util/markdown";
import { redact } from "../../util/redact";
import { PageRuntime } from "../pages/runtime";
import { continuationPage, type PageSummary, renderContinuation } from "../pages/summary";
import { harnessServices } from "../services/contracts";
import type { Services } from "../services/registry";
import { ServiceMessageSchema } from "../services/validation";
import type { Message } from "../types";
import { eventSchema } from "../types/event-schema";
import { deepCutIndex, halfCutIndex } from "./context-cut";
import { fromContextMessages, toContextMessages } from "./context-messages";
import { microcompactMessages, PRUNE_PROTECT_TOKENS } from "./microcompact";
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

const FULL_OUTPUT_MARKER = "[full output: ";
const budgetedToolMessages = new WeakSet<Message>();

export interface ToolOutputBudgetContext {
  readonly contextWindow: number;
  readonly reserveTokens: number;
  readonly usedTokens: number;
  readonly pendingCalls?: number;
  readonly logDir: string;
}

function sanitizeId(id: string): string {
  return id.replace(/[^A-Za-z0-9_-]/g, "_").slice(0, 120) || "call";
}

export async function applyToolOutputBudgets(
  messages: Message[],
  context: ToolOutputBudgetContext,
): Promise<number> {
  const start = pageStartIndex(messages);
  const indexes: number[] = [];
  for (let index = start; index < messages.length; index += 1) {
    const message = messages[index];
    if (message?.role !== "tool" || message.isError === true) continue;
    if (budgetedToolMessages.has(message)) continue;
    indexes.push(index);
  }
  if (indexes.length === 0) return 0;

  let trimmed = 0;
  let usedTokens = Math.max(0, context.usedTokens);
  let remainingCalls = Math.max(1, context.pendingCalls ?? indexes.length);
  for (const index of indexes) {
    const message = messages[index];
    if (message?.role !== "tool") continue;
    budgetedToolMessages.add(message);
    const budget = toolOutputBudget(
      { ...context, usedTokens, pendingCalls: remainingCalls },
      toolOutputClass(message.name),
    );
    const currentTokens = estimateTokens(message.content, PROFILE_4).tokens;
    if (currentTokens <= budget.tokens) {
      usedTokens += currentTokens;
      remainingCalls = Math.max(1, remainingCalls - 1);
      continue;
    }

    let suffix = "";
    if (!message.content.includes(FULL_OUTPUT_MARKER)) {
      const path = join(context.logDir, `${sanitizeId(message.toolCallId)}.log`);
      await mkdir(context.logDir, { recursive: true });
      await Bun.write(path, redact(message.content));
      suffix = `\n\n[full output: ${path}]`;
    }

    const room = Math.max(0, budget.chars - suffix.length);
    const preview = markdownExcerpt(
      "Tool result excerpt",
      [["Tool", message.name]],
      message.content,
      room,
    );
    const { memoryReferences: _references, moduleReferences: _modules, ...retained } = message;
    const nextContent = `${preview}${suffix}`;
    const next: Message = { ...retained, content: nextContent };
    budgetedToolMessages.add(next);
    messages[index] = next;
    usedTokens += estimateTokens(nextContent, PROFILE_4).tokens;
    remainingCalls = Math.max(1, remainingCalls - 1);
    trimmed += 1;
  }
  return trimmed;
}

export interface CompactionRequest {
  focus?: string | undefined;
  /**
   * - `page_checkpoint`: checkpoint the whole logical block, including every paired tool result.
   * - `context_overflow_half`: Stage 1 overflow recovery, compacting the older half of history.
   * - `context_overflow_deep`: Stage 2 overflow recovery, compacting down to a small working tail.
   */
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
  checkStablePrefix(messages, system, options.emit);

  const toolTokens = estimateTokens(JSON.stringify(options.tools.specs()), PROFILE_4).tokens;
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
  const pageStart = pageStartIndex(messages);
  let unbudgetedTokens = 0;
  let unbudgetedCount = 0;
  for (let i = pageStart; i < messages.length; i += 1) {
    const msg = messages[i];
    if (msg?.role === "tool" && msg.isError !== true && !budgetedToolMessages.has(msg)) {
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
  if (trimmedBudgets > 0) refreshStablePrefix(messages, system);

  const charEstimate = estimateContextTokens(system, toContextMessages(messages), toolTokens);
  let estimate = calibratedTokenEstimate(messages, charEstimate);
  const request = options.takeCompactionRequest?.();
  if (!request && estimate > limit * 0.8) {
    const emergency = estimate > limit;
    const micro = await microcompactMessages(messages, options.toolContext.logDir, {
      mode: emergency ? "emergency" : "proactive",
      offloadImages: emergency,
      ...(emergency
        ? { protectTokens: Math.min(PRUNE_PROTECT_TOKENS, Math.floor(limit * 0.25)) }
        : {}),
    });
    if (micro.prunedTools > 0 || micro.offloadedImages > 0) {
      if (micro.prunedTools > 0) options.toolContext.reads?.clearShownRanges();
      resetStablePrefix(messages);
      clearProviderContextTokens(messages);
      checkStablePrefix(messages, system, options.emit);
      estimate = estimateContextTokens(system, toContextMessages(messages), toolTokens);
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
  const isHalfOverflow = request?.reason === "context_overflow_half";
  const isDeepOverflow = request?.reason === "context_overflow_deep";
  const canTryWarmSummary =
    writer !== undefined &&
    options.provider !== undefined &&
    !precomputed &&
    !isDeepOverflow &&
    request?.reason !== "page_checkpoint" &&
    (!request || isHalfOverflow) &&
    estimate < apiLimit;
  const summarize = writer
    ? async (old: readonly ContextMessage[], context: SummarizeContext) => {
        const warmSummary = canTryWarmSummary
          ? await tryWarmCompactionSummary(
              messages.slice(0, old.length),
              options as WarmSummaryOptions,
              focus,
              writer.memoryCheckpoint,
            )
          : undefined;
        return writer.write(old, summaryContext(old, context), focus, warmSummary ?? precomputed);
      }
    : (old: readonly ContextMessage[], context: SummarizeContext) => {
        contextSummary = continuationPage(old, summaryContext(old, context), precomputed);
        return renderContinuation(contextSummary);
      };
  const overflowPageStart = isHalfOverflow
    ? halfCutIndex(contextMessages)
    : isDeepOverflow
      ? deepCutIndex(contextMessages, Math.floor(limit * DEEP_KEEP_SHARE))
      : undefined;
  const input = {
    system,
    messages: contextMessages,
    budget: limit + options.reserveTokens - toolTokens - 8,
    reserve: options.reserveTokens,
    summarize,
    signal: options.signal,
    ...(request?.reason === "page_checkpoint"
      ? { pageStart: contextMessages.length, force: true }
      : overflowPageStart !== undefined && overflowPageStart > 0
        ? { pageStart: overflowPageStart, force: true }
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
    const keep = Math.floor(limit * DEEP_KEEP_SHARE);
    outcome = await compactMessages(
      { ...input, pageStart: deepCutIndex(contextMessages, keep), force: true },
      state,
    );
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
  if (!outcome.compacted || !outcome.summary) {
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
  const recovery =
    request?.reason === "page_checkpoint"
      ? ""
      : await buildWorkingSetRecovery({
          ...(options.toolContext.cwd ? { cwd: options.toolContext.cwd } : {}),
          ...(options.toolContext.reads ? { reads: options.toolContext.reads } : {}),
          ...(options.toolContext.sandbox ? { sandbox: options.toolContext.sandbox } : {}),
          ...(options.toolContext.permissions
            ? { permissions: options.toolContext.permissions }
            : {}),
          ...(options.toolContext.secrets ? { secrets: options.toolContext.secrets } : {}),
          ...(options.toolContext.providerProtection
            ? { providerProtection: options.toolContext.providerProtection }
            : {}),
          priorMessages: priorSnapshot,
          budgetTokens: Math.floor(limit * 0.15),
        });
  const summaryText = `${outcome.summary}${recovery}`;
  contextSummary = writer?.last?.contextSummary ?? contextSummary;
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
  resetStablePrefix(messages);
  clearProviderContextTokens(messages);
  checkStablePrefix(messages, system, options.emit);
  const after = estimateContextTokens(system, toContextMessages(messages), toolTokens);
  const postCompactHook = await options.hooks?.run(
    "postCompact",
    {
      sessionId: options.toolContext.sessionId ?? "idle",
      cwd: options.toolContext.cwd ?? ".",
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
  const page = writer?.last;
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
