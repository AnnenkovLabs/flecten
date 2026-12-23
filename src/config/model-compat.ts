import { z } from "zod";
import { THINKING_PARAMS } from "../core/types/reasoning";

export const ReasoningReplaySchema = z.enum(["auto", "always", "never", "alias"]);

export const ThinkingParamSchema = z.enum(THINKING_PARAMS);

/** When a forced tool call is accepted: always, only with thinking turned off, or never. */
export const ForcedToolChoiceSchema = z.enum(["always", "thinking_off", "never"]);

/** How a Claude Messages request turns thinking off; "unavailable" means the model always thinks. */
export const ThinkingOffSchema = z.enum(["disabled", "between_tools", "unavailable"]);

export const ModelCompatSchema = z.object({
  reasoningReplay: ReasoningReplaySchema.optional(),
  reasoningDetails: z.enum(["auto", "always", "never"]).optional(),
  thinking: z.enum(["auto", "enabled", "disabled"]).optional(),
  thinkingParam: ThinkingParamSchema.optional(),
  thinkingKeep: z.enum(["auto", "all", "none"]).optional(),
  thinkingOff: ThinkingOffSchema.optional(),
  clearThinking: z.enum(["auto", "keep", "clear"]).optional(),
  preserveThinking: z.enum(["auto", "on", "off"]).optional(),
  promptCaching: z.boolean().optional(),
  promptCacheTtl: z.enum(["5m", "1h"]).optional(),
  deferTools: z.boolean().optional(),
  streamUsage: z.boolean().optional(),
  strictTools: z.boolean().optional(),
  forcedToolChoice: ForcedToolChoiceSchema.optional(),
  effortUpdates: z.boolean().optional(),
});

export type ForcedToolChoice = z.infer<typeof ForcedToolChoiceSchema>;
export type ModelCompat = z.infer<typeof ModelCompatSchema>;
