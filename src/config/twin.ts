import { z } from "zod";
import { ModelChoiceSchema } from "../../shared/model-choice";

export const TwinConfigSchema = z.object({
  /** Unset follows the main default model. */
  model: ModelChoiceSchema.optional(),
});

export type TwinConfig = z.infer<typeof TwinConfigSchema>;
