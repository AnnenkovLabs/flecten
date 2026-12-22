import type { ModelInfo, ReasoningChoice } from "../types";

/** Whether a chat may keep this level on this model. */
export function supportsReasoning(
  model: ModelInfo | undefined,
  reasoning: ReasoningChoice,
): boolean {
  if (reasoning === "auto") return true;
  if (model?.reasoning === false) return false;
  if (model?.reasoningMode === "toggle") return reasoning === "none";
  // A level-pinned id takes no level parameter unless it declares levels of its own.
  if (model?.effortOf) return Boolean(model.reasoningLevels?.includes(reasoning));
  return !model?.reasoningLevels?.length || model.reasoningLevels.includes(reasoning);
}
