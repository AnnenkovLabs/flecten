import type { ContextUsage } from "../agent-protocol";
import { type ContextMeter, type ContextView, contextWarning } from "../context-meter.svelte";
import { toast } from "../toast.svelte";
import type { CompactionRows } from "./compaction-rows.svelte";
import type { TokenUsageDetails } from "./token-usage";

/**
 * In dual-role conversations only Worker compacts; track Worker's context once active so the
 * meter matches what `/compact` and auto-compaction operate on.
 */
export function unifiedContextView(
  isTalker: boolean,
  primary: ContextMeter,
  worker: ContextMeter,
  fallbackWindow: number,
  usage: TokenUsageDetails,
  rows: CompactionRows,
): ContextView {
  const meter = isTalker && worker.used > 0 ? worker : primary;
  const compaction = { compacting: rows.running, compactable: rows.compactable };
  return { ...meter.view(fallbackWindow), ...compaction, usage };
}

export function applyContextUsage(
  meter: ContextMeter,
  usage: ContextUsage,
  suppressWarning: boolean,
): void {
  const threshold = meter.apply(usage);
  if (threshold !== undefined && !suppressWarning) toast.show(contextWarning(threshold));
}
