import { z } from "zod";
import { ModelChoiceSchema } from "../../shared/model-choice";

export const SmallTasksConfigSchema = z.object({
  /** Empty provider follows the active model's provider; empty model disables small-task generation. */
  provider: z.string().default(""),
  model: z.string().default(""),
  reasoning: ModelChoiceSchema.shape.reasoning,
  variant: ModelChoiceSchema.shape.variant,
});

export type SmallTasksConfig = z.infer<typeof SmallTasksConfigSchema>;
