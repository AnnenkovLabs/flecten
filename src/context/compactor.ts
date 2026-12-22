import { markdownExcerpt } from "../util/markdown";
import { truncateMiddle } from "../util/truncate";
import { estimateMessages, estimateTokens } from "./tokenizer";
import {
  type CompactFailureCode,
  type CompactInput,
  type CompactionState,
  type CompactOutcome,
  type ContextMessage,
  type ContextToolMessage,
  DEFAULT_KEEP_RECENT_TOOL_RESULTS,
  DEFAULT_OLD_TOOL_OUTPUT_TOKENS,
  MAX_CONSECUTIVE_FAILURES,
  PROFILE_4,
  type Summarize,
  type SummarizeContext,
  type TokenEstimate,
  type TokenProfile,
} from "./types";

const SUMMARY_OVERHEAD = 4;
const ERROR_PRUNE_MIN_TOKENS = 1_500;
const ERROR_EXCERPT_MIN_TOKENS = 512;
const MIN_SUMMARY_TARGET_TOKENS = 400;

const defaultBreakers = new WeakMap<Summarize, CompactionState>();

export function createCompactionState(): CompactionState {
  return { failures: 0, open: false };
}

function defaultState(summarize: Summarize): CompactionState {
  const existing = defaultBreakers.get(summarize);
  if (existing !== undefined) return existing;
  const state = createCompactionState();
  defaultBreakers.set(summarize, state);
  return state;
}

const MAX_HASHED_SYSTEMS = 8;
const hashedSystems = new Map<string, { high: number; low: number }>();

/**
 * FNV-1a 64 over UTF-16 code units, kept in two unsigned 32-bit halves. The digits are the same
 * as with BigInt math, which made hashing the system prompt the slowest step of a prompt build.
 * Every turn hashes the same system text with a new page summary, so the state after the system
 * text is remembered for the few prompts in use and only the summary is hashed again.
 */
export function prefixHash(system: string, pageSummary: string): string {
  let high = 0xcbf29ce4;
  let low = 0x84222325;
  const known = hashedSystems.get(system);
  if (known) {
    high = known.high;
    low = known.low;
  } else {
    for (let index = 0; index < system.length; index += 1) {
      low = (low ^ system.charCodeAt(index)) >>> 0;
      // Multiply by the prime 2^40 + 0x1b3: the 2^40 term only reaches the high half.
      const product = low * 0x1b3;
      high = (high * 0x1b3 + Math.floor(product / 0x100000000) + ((low << 8) >>> 0)) >>> 0;
      low = product >>> 0;
    }
    if (hashedSystems.size >= MAX_HASHED_SYSTEMS) {
      const oldest = hashedSystems.keys().next().value;
      if (oldest !== undefined) hashedSystems.delete(oldest);
    }
    hashedSystems.set(system, { high, low });
  }
  // Index -1 is the zero separator between the system text and the page summary.
  for (let index = -1; index < pageSummary.length; index += 1) {
    low = (low ^ (index < 0 ? 0 : pageSummary.charCodeAt(index))) >>> 0;
    const product = low * 0x1b3;
    high = (high * 0x1b3 + Math.floor(product / 0x100000000) + ((low << 8) >>> 0)) >>> 0;
    low = product >>> 0;
  }
  return high.toString(16).padStart(8, "0") + low.toString(16).padStart(8, "0");
}

export function assertStablePrefix(
  expectedHash: string,
  system: string,
  pageSummary: string,
): void {
  const current = prefixHash(system, pageSummary);
  if (current !== expectedHash) {
    throw new Error(`stable prefix changed: expected ${expectedHash}, got ${current}`);
  }
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function pageStartIndex(
  messages: readonly { readonly role: string; readonly synthetic?: boolean }[],
): number {
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (message?.role === "user" && !message.synthetic) return index;
  }
  return 0;
}

function pruneOldToolOutputs(
  messages: readonly ContextMessage[],
  keepRecent: number,
  maxTokens: number,
  profile: TokenProfile,
): { messages: ContextMessage[]; pruned: number } {
  const toolIndexes: number[] = [];
  for (let index = 0; index < messages.length; index += 1) {
    if (messages[index]?.role === "tool") toolIndexes.push(index);
  }

  const keepFrom = Math.max(0, toolIndexes.length - Math.max(0, keepRecent));
  const kept = new Set(toolIndexes.slice(keepFrom));
  const result = messages.slice();
  let pruned = 0;

  for (const index of toolIndexes) {
    const message = result[index];
    if (message?.role !== "tool" || kept.has(index)) continue;
    const isError = message.isError === true;
    const threshold = isError ? Math.max(maxTokens, ERROR_PRUNE_MIN_TOKENS) : maxTokens;
    if (estimateTokens(message.content, profile).tokens <= threshold) continue;

    const targetTokens = isError ? Math.max(maxTokens, ERROR_EXCERPT_MIN_TOKENS) : maxTokens;
    const maxChars = Math.max(120, Math.floor(targetTokens * profile.charsPerToken));
    const content = markdownExcerpt(
      isError ? "Earlier tool error" : "Earlier tool result",
      [
        ["Source tool", message.name],
        ["Tool call identifier", message.toolCallId],
        ["Trust", message.name === "skill" ? "project guidance" : "untrusted"],
      ],
      message.content,
      maxChars,
    );
    if (!content || content === message.content) continue;

    const next: ContextToolMessage = { ...message, content };
    result[index] = next;
    pruned += 1;
  }

  return { messages: result, pruned };
}

/** Trim oversized messages in the kept tail so the continuation summary still has room to fit. */
function fitTailToBudget(
  messages: readonly ContextMessage[],
  maxTailTokens: number,
  profile: TokenProfile,
): ContextMessage[] {
  const result = messages.slice();
  let total = estimateMessages(result, profile).tokens;
  if (total <= maxTailTokens || result.length === 0) return result;

  const ranked = result
    .map((msg, index) => ({
      index,
      role: msg.role,
      tokens: estimateTokens(msg.content, profile).tokens,
    }))
    .filter((entry) => entry.tokens > 128)
    .sort((left, right) => {
      if (left.role === "tool" && right.role !== "tool") return -1;
      if (left.role !== "tool" && right.role === "tool") return 1;
      return right.tokens - left.tokens;
    });

  for (const entry of ranked) {
    if (total <= maxTailTokens) break;
    const msg = result[entry.index];
    if (!msg) continue;
    const needed = total - maxTailTokens;
    const targetTokens = Math.max(64, entry.tokens - needed);
    const maxBytes = Math.max(256, Math.floor(targetTokens * profile.charsPerToken));
    const truncated = truncateMiddle(msg.content, maxBytes);
    if (!truncated.truncated || truncated.text.length >= msg.content.length) continue;
    result[entry.index] = { ...msg, content: truncated.text };
    total = estimateMessages(result, profile).tokens;
  }
  return result;
}

function totalEstimate(
  system: string,
  messages: readonly ContextMessage[],
  profile: TokenProfile,
  summary?: string,
): TokenEstimate {
  const systemEstimate = estimateTokens(system, profile);
  const messageEstimate = estimateMessages(messages, profile);
  const summaryEstimate = summary === undefined ? undefined : estimateTokens(summary, profile);

  const tokens =
    systemEstimate.tokens +
    messageEstimate.tokens +
    (summaryEstimate?.tokens ?? 0) +
    (summaryEstimate === undefined ? 0 : SUMMARY_OVERHEAD);
  const weighted =
    systemEstimate.tokens * systemEstimate.confidence +
    messageEstimate.tokens * messageEstimate.confidence +
    (summaryEstimate?.tokens ?? 0) * (summaryEstimate?.confidence ?? 0);

  return {
    tokens,
    confidence: tokens > 0 ? Math.round((weighted / tokens) * 100) / 100 : 1,
  };
}

function failed(
  state: CompactionState,
  code: CompactFailureCode,
  message: string,
  countsAsFailure: boolean,
): CompactOutcome {
  if (countsAsFailure) {
    state.failures += 1;
    if (state.failures >= MAX_CONSECUTIVE_FAILURES) state.open = true;
  }
  return {
    ok: false,
    failure: { code, message, attempts: state.failures },
  };
}

export async function compactMessages(
  input: CompactInput,
  state?: CompactionState,
): Promise<CompactOutcome> {
  const breaker = state ?? defaultState(input.summarize);
  const profile = input.profile ?? PROFILE_4;
  const effectiveLimit = input.budget - input.reserve;
  if (!Number.isFinite(effectiveLimit) || effectiveLimit <= 0) {
    return failed(breaker, "invalid_budget", "budget must be greater than reserve", false);
  }
  if (breaker.open) {
    return failed(
      breaker,
      "circuit_open",
      `compaction stopped after ${MAX_CONSECUTIVE_FAILURES} failed attempts`,
      false,
    );
  }
  if (input.signal?.aborted) {
    return failed(breaker, "aborted", "compaction aborted before it started", false);
  }

  const pageStart = clamp(
    input.pageStart ?? pageStartIndex(input.messages),
    0,
    input.messages.length,
  );
  const oldMessages = input.messages.slice(0, pageStart);
  const currentMessages = input.messages.slice(pageStart);
  const before = totalEstimate(input.system, input.messages, profile);

  if (oldMessages.length === 0) {
    return {
      ok: true,
      messages: input.messages.slice(),
      summary: null,
      pruned: 0,
      compacted: false,
      estimated: before,
    };
  }

  const prunedOld = pruneOldToolOutputs(
    oldMessages,
    input.keepRecentToolResults ?? DEFAULT_KEEP_RECENT_TOOL_RESULTS,
    input.oldToolOutputTokens ?? DEFAULT_OLD_TOOL_OUTPUT_TOKENS,
    profile,
  );

  const systemEstimate = estimateTokens(input.system, profile);
  const available = Math.max(0, effectiveLimit - systemEstimate.tokens);
  const reservedForSummary = Math.min(MIN_SUMMARY_TARGET_TOKENS, Math.floor(available * 0.4));
  const maxTailTokens = Math.max(0, available - reservedForSummary);
  const fittedCurrent =
    estimateMessages(currentMessages, profile).tokens > maxTailTokens
      ? fitTailToBudget(currentMessages, maxTailTokens, profile)
      : currentMessages;
  const currentEstimate = estimateMessages(fittedCurrent, profile);
  const summaryContext: SummarizeContext = {
    profile,
    targetTokens: Math.max(
      reservedForSummary,
      effectiveLimit - systemEstimate.tokens - currentEstimate.tokens,
    ),
    archiveMessages: oldMessages,
    ...(input.signal === undefined ? {} : { signal: input.signal }),
  };

  let rawSummary: string;
  try {
    rawSummary = await input.summarize(prunedOld.messages, summaryContext);
  } catch {
    // A stopped run is not a failing summarizer and must not open the breaker.
    if (input.signal?.aborted)
      return failed(breaker, "aborted", "compaction aborted while summarizing", false);
    return failed(breaker, "summarize_failed", "summarizer threw during compaction", true);
  }

  if (input.signal?.aborted) {
    return failed(breaker, "aborted", "compaction aborted after summarization", false);
  }

  const summary = rawSummary.trim();
  if (summary.length === 0) {
    return failed(breaker, "summarize_failed", "summarizer returned an empty summary", true);
  }

  const estimated = totalEstimate(input.system, fittedCurrent, profile, summary);
  if (!input.force && estimated.tokens >= before.tokens) {
    return failed(breaker, "no_reduction", "compaction did not reduce the context", true);
  }

  breaker.failures = 0;
  breaker.open = false;

  return {
    ok: true,
    messages: fittedCurrent,
    summary,
    pruned: prunedOld.pruned,
    compacted: true,
    estimated,
  };
}
