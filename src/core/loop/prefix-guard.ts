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
const LARGE_WINDOW_RATIO = 0.68;
const LARGE_WINDOW_MAX_WORKING_SET = 650_000;

interface PrefixState {
  pageStart: number;
  hash: string;
  seenLen: number;
  midHash: string;
}

export interface ProviderTokenCalibration {
  readonly atCount: number;
  readonly tokens: number;
}

const prefixStates = new WeakMap<Message[], PrefixState>();
const providerTokenStates = new WeakMap<Message[], ProviderTokenCalibration>();

export function recordProviderContextTokens(
  messages: Message[],
  tokens: number,
  atCount = messages.length,
): void {
  if (tokens > 0) providerTokenStates.set(messages, { atCount, tokens });
}

export function snapshotProviderContextTokens(
  messages: Message[],
): ProviderTokenCalibration | undefined {
  return providerTokenStates.get(messages);
}

export function restoreProviderContextTokens(
  messages: Message[],
  snapshot: ProviderTokenCalibration | undefined,
): void {
  if (!snapshot || snapshot.tokens <= 0 || snapshot.atCount < 0) return;
  providerTokenStates.set(messages, { atCount: snapshot.atCount, tokens: snapshot.tokens });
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

/**
 * Scales working-set limits proportionally for large-context models (>250K) instead of
 * capping 1M-window models to 140K, preserving KV-cache continuity on long trajectories.
 */
export function effectiveWorkingSetLimit(
  window: number,
  reserve: number,
  workingSet?: number,
): number {
  const apiLimit = window - reserve;
  const proportional = Math.min(
    Math.floor(window * LARGE_WINDOW_RATIO),
    LARGE_WINDOW_MAX_WORKING_SET,
  );
  const ceiling = workingSet ?? (window > LARGE_WINDOW_THRESHOLD ? proportional : apiLimit);
  return Math.min(apiLimit, ceiling);
}

function systemKey(system: string, toolsKey?: string): string {
  return toolsKey === undefined ? system : `${system}\0${toolsKey}`;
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

export function stablePrefixHash(
  system: string,
  messages: readonly Message[],
  toolsKey?: string,
): string {
  return prefixHash(systemKey(system, toolsKey), boundaryPrefix(messages).prefix);
}

export function refreshStablePrefix(messages: Message[], system: string, toolsKey?: string): void {
  const key = systemKey(system, toolsKey);
  const { pageStart, prefix } = boundaryPrefix(messages);
  prefixStates.set(messages, {
    pageStart,
    hash: prefixHash(key, prefix),
    seenLen: messages.length,
    midHash: midHash(key, messages, pageStart, messages.length),
  });
}

/**
 * Verifies prefix immutability across turns:
 * - Rejects system, tools or prior-page drift via HarnessError (context_overflow).
 * - Tracks mid-page prefix hash through the full seen page without emitting persistent notices.
 */
export function checkStablePrefix(
  messages: Message[],
  system: string,
  _emit?: (event: LoopEvent) => void,
  toolsKey?: string,
): { drifted: boolean } {
  const key = systemKey(system, toolsKey);
  const { pageStart, prefix } = boundaryPrefix(messages);
  const current = prefixHash(key, prefix);
  const state = prefixStates.get(messages);
  let drifted = false;
  if (state !== undefined && state.pageStart === pageStart) {
    try {
      assertStablePrefix(state.hash, key, prefix);
    } catch (error) {
      const msg = error instanceof Error ? error.message : String(error);
      throw new HarnessError("context_overflow", msg, { cause: error });
    }
    drifted =
      state.seenLen > pageStart &&
      (messages.length < state.seenLen ||
        midHash(key, messages, pageStart, state.seenLen) !== state.midHash);
  }
  prefixStates.set(messages, {
    pageStart,
    hash: current,
    seenLen: messages.length,
    midHash: midHash(key, messages, pageStart, messages.length),
  });
  return { drifted };
}
