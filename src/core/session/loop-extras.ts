import type { RunGuardOptions } from "../loop/run-guards";
import type { SessionOptions } from "./options";

/** Working set and per-run guards; summary wakes, structured roles and the talker skip guards. */
export function sessionLoopExtras(
  options: SessionOptions,
  summaryWake: boolean,
): {
  workingSetTokens?: number;
  guards?: RunGuardOptions;
  critic?: boolean;
  turnMeter?: boolean;
} {
  const workingSet = options.context.workingSetTokens
    ? { workingSetTokens: options.context.workingSetTokens }
    : {};
  if (summaryWake || options.responseFormat === "structured" || options.role === "talker") {
    return workingSet;
  }
  return {
    ...workingSet,
    ...(options.critic ? { critic: true } : {}),
    ...(options.turnMeter ? { turnMeter: true } : {}),
    guards: {
      stepReflection: options.loop.stepReflection !== false,
      // Top-level reasoning effort stays constant across a session to preserve provider KV-cache.
      reasoningSandwich: false,
    },
  };
}
