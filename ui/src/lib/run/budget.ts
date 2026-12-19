// The run budget as short meters: spent against the limit for tokens, money and time.
import { formatTokens } from "../format";
import { t } from "../i18n.svelte";
import type { AgentBudget } from "../types";

export interface BudgetMeter {
  kind: "tokens" | "cost" | "wall_clock";
  label: string;
  /** Spent share of the limit, 0..1. */
  ratio: number;
}

function minutes(ms: number): string {
  const value = ms / 60_000;
  return value < 10 ? value.toFixed(1) : String(Math.round(value));
}

function share(spent: number, limit: number): number {
  return limit > 0 ? Math.min(1, Math.max(0, spent / limit)) : 0;
}

/** Only limits that are set, in the order tokens, cost, time. */
export function budgetMeters(budget: AgentBudget): BudgetMeter[] {
  const { limits, spent } = budget;
  const meters: BudgetMeter[] = [];
  if (limits.tokens) {
    meters.push({
      kind: "tokens",
      label: t("{0} of {1} tokens", [formatTokens(spent.tokens), formatTokens(limits.tokens)]),
      ratio: share(spent.tokens, limits.tokens),
    });
  }
  if (limits.costUsd) {
    const cost = spent.costUsd;
    // biome-ignore lint/suspicious/noTemplateCurlyInString: Dictionary key uses numbered placeholders.
    const costKey = "${0} of ${1}";
    const label =
      cost === undefined
        ? t("Cost unavailable")
        : t(costKey, [cost.toFixed(2), limits.costUsd.toFixed(2)]);
    meters.push({
      kind: "cost",
      label,
      ratio: cost === undefined ? 0 : share(cost, limits.costUsd),
    });
  }
  if (limits.wallClockMs) {
    meters.push({
      kind: "wall_clock",
      label: t("{0} of {1} min", [minutes(spent.wallClockMs), minutes(limits.wallClockMs)]),
      ratio: share(spent.wallClockMs, limits.wallClockMs),
    });
  }
  return meters;
}

/** Time and money of an open-ended run so far. Tokens stand in when the model has no price. */
export function spentSoFar(elapsedMs: number, budget: AgentBudget | null): string {
  const total = Math.floor(Math.max(0, elapsedMs) / 60_000);
  const hours = Math.floor(total / 60);
  const time = [
    ...(hours > 0 ? [t("{0} hr", [hours])] : []),
    ...(total % 60 > 0 || hours === 0 ? [t("{0} min{1}", [total % 60, ""])] : []),
  ].join(" ");
  if (!budget) return time;
  const { costUsd, tokens } = budget.spent;
  const spent =
    costUsd === undefined ? t("{0} tokens", [formatTokens(tokens)]) : `$${costUsd.toFixed(2)}`;
  return `${time} · ${spent}`;
}

/** Calm under 80 %, a warning near the limit, red once a limit stopped the run. */
export function budgetTone(
  budget: AgentBudget,
  meters: readonly BudgetMeter[],
): "ok" | "warn" | "over" {
  if (budget.exceeded) return "over";
  return meters.some((meter) => meter.ratio >= 0.8) ? "warn" : "ok";
}
