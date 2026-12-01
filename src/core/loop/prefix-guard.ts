import {
  assertStablePrefix,
  type ContextMessage,
  estimateMessages,
  estimateTokens,
  PROFILE_4,
  pageStartIndex,
  prefixHash,
} from "../../context";
import { HarnessError } from "../../errors";
import type { Message } from "../types";
import { toContextMessages } from "./context-messages";
import type { LoopEvent } from "./types";

const LARGE_WINDOW_THRESHOLD = 250_000;
const LARGE_WINDOW_WORKING_SET = 140_000;

interface PrefixState {
  pageStart: number;
  hash: string;
  seenLen: number;
  midHash: string;
}

const prefixStates = new WeakMap<Message[], PrefixState>();
const providerTokenStates = new WeakMap<Message[], { atCount: number; tokens: number }>();

export function recordProviderContextTokens(
  messages: Message[],
  tokens: number,
  atCount = messages.length,
): void {
  if (tokens > 0) providerTokenStates.set(messages, { atCount, tokens });
}

export function clearProviderContextTokens(messages: Message[]): void {
  providerTokenStates.delete(messages);
}

export function calibratedTokenEstimate(messages: Message[], charEstimate: number): number {
  const cal = providerTokenStates.get(messages);
  if (!cal || messages.length < cal.atCount) return charEstimate;
  const tail = estimateMessages(toContextMessages(messages.slice(cal.atCount)), PROFILE_4).tokens;
  return Math.max(charEstimate, cal.tokens + tail);
}

export function estimateContextTokens(
  system: string,
  messages: readonly ContextMessage[],
  toolTokens: number,
): number {
  return (
    estimateMessages(messages, PROFILE_4).tokens +
    estimateTokens(system, PROFILE_4).tokens +
    toolTokens
  );
}

/** Caps 1M-context models to a 140K working-set ceiling unless explicitly configured. */
export function effectiveWorkingSetLimit(
  window: number,
  reserve: number,
  workingSet?: number,
): number {
  const apiLimit = window - reserve;
  const ceiling =
    workingSet ?? (window > LARGE_WINDOW_THRESHOLD ? LARGE_WINDOW_WORKING_SET : apiLimit);
  return Math.min(apiLimit, ceiling);
}

function boundaryPrefix(messages: readonly Message[]): { pageStart: number; prefix: string } {
  const pageStart = pageStartIndex(messages);
  return { pageStart, prefix: JSON.stringify(messages.slice(0, pageStart)) };
}

function midHash(system: string, messages: readonly Message[], start: number, end: number): string {
  return end <= start ? "" : prefixHash(system, JSON.stringify(messages.slice(start, end)));
}

export function resetStablePrefix(messages: readonly Message[]): void {
  prefixStates.delete(messages as Message[]);
}

export function stablePrefixHash(system: string, messages: readonly Message[]): string {
  return prefixHash(system, boundaryPrefix(messages).prefix);
}

export function refreshStablePrefix(messages: Message[], system: string): void {
  const { pageStart, prefix } = boundaryPrefix(messages);
  const midEnd = Math.max(pageStart, messages.length - 1);
  prefixStates.set(messages, {
    pageStart,
    hash: prefixHash(system, prefix),
    seenLen: messages.length,
    midHash: midHash(system, messages, pageStart, midEnd),
  });
}

/**
 * Verifies prefix immutability across turns:
 * - Rejects system or prior-page drift via HarnessError (context_overflow).
 * - Tracks mid-page prefix hash even when pageStart === 0, emitting a non-fatal notice on drift.
 */
export function checkStablePrefix(
  messages: Message[],
  system: string,
  emit?: (event: LoopEvent) => void,
): void {
  const { pageStart, prefix } = boundaryPrefix(messages);
  const current = prefixHash(system, prefix);
  const state = prefixStates.get(messages);
  if (state !== undefined && state.pageStart === pageStart) {
    try {
      assertStablePrefix(state.hash, system, prefix);
    } catch (error) {
      const msg = error instanceof Error ? error.message : String(error);
      throw new HarnessError("context_overflow", msg, { cause: error });
    }
    const prevEnd = Math.max(pageStart, state.seenLen - 1);
    const drifted =
      prevEnd > pageStart &&
      (messages.length < prevEnd ||
        midHash(system, messages, pageStart, prevEnd) !== state.midHash);
    if (drifted) {
      emit?.({
        type: "notice.applied",
        text: "Stable prefix drifted inside the active page; prompt cache may miss.",
        internal: true,
      });
    }
  }
  const nextEnd = Math.max(pageStart, messages.length - 1);
  prefixStates.set(messages, {
    pageStart,
    hash: current,
    seenLen: messages.length,
    midHash: midHash(system, messages, pageStart, nextEnd),
  });
}
