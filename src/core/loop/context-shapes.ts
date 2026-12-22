import { type ContextMessage, estimateTokens, PROFILE_4 } from "../../context";
import type { PageSummary } from "../pages/summary";
import type { Services } from "../services/registry";
import type { Message } from "../types";
import type { CompactionOrigin } from "./compaction-life";
import { toContextMessages } from "./context-messages";
import { estimateContextTokens } from "./prefix-guard";
import type { LoopOptions } from "./types";

export interface CompactionRequest extends CompactionOrigin {
  focus?: string | undefined;
  /** The caller already tried the model and it gave nothing. */
  fallback?: boolean | undefined;
  /** `page_checkpoint`, `context_overflow_half` (Stage 1), or `context_overflow_deep` (Stage 2). */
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

/** Tokens of recent history a cut inside a long page keeps verbatim. */
export function deepKeepTokens(limit: number, estimate: number): number {
  return Math.max(256, Math.floor(Math.min(limit, estimate) * DEEP_KEEP_SHARE));
}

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
  | "stopSignal"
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

export function emitUsage(options: CompactionOptions, used: number): void {
  options.emit({
    type: "context.usage",
    used,
    window: options.contextWindow,
    reserve: options.reserveTokens,
    source: "estimate",
  });
}

/** Size of the request a compaction outcome would produce. */
export function estimateWith(
  outcome: { readonly messages: readonly ContextMessage[]; readonly summary: string | null },
  system: string,
  toolTokens: number,
): number {
  const summary = outcome.summary ? [{ role: "user" as const, content: outcome.summary }] : [];
  return estimateContextTokens(system, [...summary, ...outcome.messages], toolTokens);
}
