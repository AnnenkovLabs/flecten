export {
  isReasoningEffort,
  nearestReasoningEffort,
  REASONING_EFFORTS,
  type ReasoningEffort,
} from "../../../shared/reasoning-effort";

/** The level a message was sent with; "auto" means no level was sent. */
export type SentEffort = import("../../../shared/reasoning-effort").ReasoningEffort | "auto";

export const THINKING_PARAMS = [
  "auto",
  "thinking",
  "enable_thinking",
  "chat_template_kwargs",
  "none",
] as const;

export type ThinkingParam = (typeof THINKING_PARAMS)[number];
