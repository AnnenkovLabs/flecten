/** Who asked for a compaction. */
export type CompactionTrigger = "manual" | "automatic" | "agent";

/**
 * Life of one compaction before and around its result. `context.compacted` is the successful
 * end; a start without an end means the process stopped in between.
 */
export type CompactionProgress = {
  /** Ties the states of one compaction together. */
  id: string;
  status: "scheduled" | "started" | "failed" | "cancelled";
  trigger: CompactionTrigger;
  /** Estimated tokens before, known once it starts. */
  before?: number;
  focus?: string;
  /** Why it failed or was cancelled: a code, never prose. */
  reason?: CompactionReason;
  /** The error text behind reason "error". */
  detail?: string;
};

export const COMPACTION_REASONS = [
  "nothing_to_compact",
  "no_reduction",
  "summarize_failed",
  "circuit_open",
  "invalid_budget",
  "aborted",
  "hook_denied",
  "trimmed",
  "interrupted",
  "error",
] as const;
export type CompactionReason = (typeof COMPACTION_REASONS)[number];

/** The event as the UI receives it. */
export type CompactionNotice = {
  type: "context.compaction";
  sessionId: string;
} & CompactionProgress;

/** What `context.compacted` carries about the compaction it ends. */
export interface CompactionEnd {
  type: "context.compacted";
  sessionId: string;
  id?: string;
  trigger?: CompactionTrigger;
  /** A simpler summary was made because the model gave none. */
  fallback?: boolean;
}

export type CompactCommand = {
  type: "context.compact";
  requestId: string;
  sessionId?: string;
  focus?: string;
  /** `cancel` drops a waiting request, `check` asks whether there is anything to compact. */
  action?: "cancel" | "check";
};

/** Answer fields of `context.compact`, besides `compacted`, `scheduled` and `context`. */
export interface CompactReply {
  /** An idle compaction was already running. */
  running?: boolean;
  reason?: CompactionReason;
  compactable?: boolean;
  cancelled?: boolean;
}
