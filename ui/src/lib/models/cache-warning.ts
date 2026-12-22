import type { ContextView } from "../context-meter.svelte";
import type { ModelInfo, ReasoningChoice } from "../types";

export interface Selection {
  provider: string;
  model: string;
  reasoning: ReasoningChoice;
  variant: string | undefined;
}

export interface CacheWarning {
  tokens: number;
  /** Dollars to read the context again; absent when the price is unknown. */
  cost: number | undefined;
  compact: boolean;
}

/** Below this, reading the chat again costs cents and is not worth a question. */
const SMALL_CONTEXT = 10_000;

export function sameSelection(a: Selection, b: Selection): boolean {
  return (
    a.provider === b.provider &&
    a.model === b.model &&
    a.reasoning === b.reasoning &&
    a.variant === b.variant
  );
}

export function cacheWarning(
  current: Selection,
  next: Selection,
  target: ModelInfo | undefined,
  context: ContextView | undefined,
): CacheWarning | undefined {
  if (!context || sameSelection(current, next)) return undefined;
  // A provider that reports no usage leaves the cost unknown: the reply still happened.
  const replied =
    (context.usage?.total.output ?? 0) > 0 ||
    (context.usage && context.usage.completedCost === undefined);
  if (!replied || context.used < SMALL_CONTEXT) return undefined;
  const effortOnly =
    current.provider === next.provider &&
    current.model === next.model &&
    current.variant === next.variant;
  // Turning thinking off or on loses the cache even where another effort level keeps it.
  const toggled = (current.reasoning === "none") !== (next.reasoning === "none");
  if (effortOnly && !toggled && target?.keepsCacheOnEffortChange) return undefined;
  const price =
    (next.variant ? target?.variants?.[next.variant]?.cost?.input : undefined) ??
    target?.cost?.input;
  const cost = price ? (context.used / 1_000_000) * price : undefined;
  return {
    tokens: context.used,
    cost: cost !== undefined && cost >= 0.01 ? cost : undefined,
    compact: context.window > 0 && context.used > context.window / 2,
  };
}
