import { REASONING_EFFORTS, type ReasoningEffort } from "../types/reasoning";

export interface SandwichTurn {
  /** 1-based model request index within the run. */
  readonly turn: number;
  readonly hasMutations: boolean;
  /** The previous turn failed verification, was refused completion or got stuck. */
  readonly boost: boolean;
  /** Effort configured for the session; undefined means the provider default. */
  readonly base?: ReasoningEffort | undefined;
}

const HIGH = REASONING_EFFORTS.indexOf("high");
const XHIGH = REASONING_EFFORTS.indexOf("xhigh");

/**
 * Reasoning sandwich (LangChain deep agents): think hardest while planning and while verifying or
 * recovering, spend `high` on routine implementation turns. An explicit low or medium effort is
 * the user's speed choice and stays as is; an explicit `max` stays the peak. The provider clamps
 * the result to the levels the model supports.
 */
export function sandwichReasoning(state: SandwichTurn): ReasoningEffort | undefined {
  const baseIndex = state.base === undefined ? -1 : REASONING_EFFORTS.indexOf(state.base);
  if (state.base !== undefined && baseIndex < HIGH) return state.base;
  const peak: ReasoningEffort = baseIndex > XHIGH && state.base ? state.base : "xhigh";
  if (state.boost || (state.turn <= 1 && !state.hasMutations)) return peak;
  return "high";
}
