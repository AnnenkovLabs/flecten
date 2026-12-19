import type { Difficulty } from "../../../shared/difficulty";
import type { SubagentRunnerFactory } from "../../tools/task/run";
import type { RunClock } from "../session/run-clock";
import type { ReasoningEffort } from "../types";

/** What a child takes from the run that starts it: its time, the reasoning override and the Flash mode. */
export function inheritByChildren(
  options: {
    subagentRunnerFactory?: SubagentRunnerFactory | undefined;
    providerId: string;
    model: string;
    variant?: string | undefined;
  },
  reasoning: ReasoningEffort | undefined,
  difficulty: Difficulty | undefined,
  clock: RunClock,
): { subagentRunnerFactory?: SubagentRunnerFactory } {
  const factory = options.subagentRunnerFactory;
  const flash = difficulty === "flash";
  if (!factory) return {};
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
            clock: clock.child(),
            ...(reasoning ? { parentModel: { ...parent, ...request.parentModel, reasoning } } : {}),
            ...(flash ? { difficulty: "flash" as const } : {}),
          }),
      };
    },
  };
}
