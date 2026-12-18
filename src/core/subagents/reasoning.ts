import type { SubagentRunnerFactory } from "../../tools/task/run";
import type { ReasoningEffort } from "../types";

export function withSubagentReasoning(
  options: {
    subagentRunnerFactory?: SubagentRunnerFactory | undefined;
    providerId: string;
    model: string;
    variant?: string | undefined;
  },
  reasoning: ReasoningEffort | undefined,
): { subagentRunnerFactory?: SubagentRunnerFactory } {
  const factory = options.subagentRunnerFactory;
  if (!factory || !reasoning) return {};
  const parent = {
    provider: options.providerId,
    model: options.model,
    ...(options.variant ? { variant: options.variant } : {}),
  };
  return {
    subagentRunnerFactory: (toolCtx) => {
      const invocation = factory(toolCtx);
      return {
        ...invocation,
        runChild: (request) =>
          invocation.runChild({
            ...request,
            parentModel: { ...parent, ...request.parentModel, reasoning },
          }),
      };
    },
  };
}
