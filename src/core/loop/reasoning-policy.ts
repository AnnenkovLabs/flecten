import type { ReasoningEffort } from "../types/reasoning";

export interface SandwichTurn {
  /** 1-based model request index within the run. */
  readonly turn: number;
  readonly hasMutations: boolean;
  /** The previous turn failed verification, was refused completion or got stuck. */
  readonly boost: boolean;
  /** Effort configured for the session; undefined means the provider default. */
  readonly base?: ReasoningEffort | undefined;
}

/**
 * Preserves the configured top-level reasoning effort across every turn of a session.
 *
 * Switching top-level `reasoning.effort` or `thinking.budget_tokens` mid-conversation renders
 * into the provider prompt prefix and invalidates the KV-cache on both Anthropic and OpenAI,
 * multiplying input cost and latency, so turns never change it by themselves. A change the user
 * makes keeps the cache on the vendors' own APIs (see `providers/effort-cache.ts`). Delegate
 * higher-effort review to an isolated fresh-context critic instead.
 */
export function sandwichReasoning(state: SandwichTurn): ReasoningEffort | undefined {
  return state.base;
}
