import type { RunGuardOptions } from "../loop/run-guards";
import { compileModelProfile } from "./model-profile";
import type { SessionOptions } from "./options";

/** Working set and per-run guards; summary wakes, structured roles and the talker skip guards. */
export function sessionLoopExtras(
  options: SessionOptions,
  summaryWake: boolean,
): { workingSetTokens?: number; guards?: RunGuardOptions } {
  const workingSet = options.context.workingSetTokens
    ? { workingSetTokens: options.context.workingSetTokens }
    : {};
  if (summaryWake || options.responseFormat === "structured" || options.role === "talker") {
    return workingSet;
  }
  const profile = compileModelProfile(options.model, options.providerId);
  return {
    ...workingSet,
    guards: {
      stepReflection: options.loop.stepReflection !== false,
      reasoningSandwich: options.loop.reasoningSandwich !== false && profile.reasoningSandwich,
    },
  };
}
