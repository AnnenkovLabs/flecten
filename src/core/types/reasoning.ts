export {
  isReasoningEffort,
  nearestReasoningEffort,
  REASONING_EFFORTS,
  type ReasoningEffort,
  THINKING_PARAMS,
  type ThinkingParam,
} from "../../../shared/reasoning-effort";

/** The level a message was sent with; "auto" means no level was sent. */
export type SentEffort = import("../../../shared/reasoning-effort").ReasoningEffort | "auto";
