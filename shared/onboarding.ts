import { z } from "zod";

export const ONBOARDING_STEPS = ["provider", "theme", "telemetry"] as const;
export type OnboardingStepId = (typeof ONBOARDING_STEPS)[number];

export const OnboardingStepSchema = z.enum(ONBOARDING_STEPS);

/** Legacy configs with `completed: true` and no `completedSteps` finished these sections. */
export const LEGACY_COMPLETED_STEPS: readonly OnboardingStepId[] = ["provider", "telemetry"];

export interface OnboardingState {
  completed: boolean;
  completedSteps?: OnboardingStepId[] | undefined;
}

export function completedOnboardingSteps(
  onboarding: OnboardingState | undefined,
): Set<OnboardingStepId> {
  if (!onboarding) return new Set();
  if (Array.isArray(onboarding.completedSteps)) return new Set(onboarding.completedSteps);
  if (onboarding.completed) return new Set(LEGACY_COMPLETED_STEPS);
  return new Set();
}

export function pendingOnboardingSteps(
  onboarding: OnboardingState | undefined,
  options: { providerConnected?: boolean; forceFull?: boolean } = {},
): OnboardingStepId[] {
  if (options.forceFull) return [...ONBOARDING_STEPS];
  const seen = completedOnboardingSteps(onboarding);
  return ONBOARDING_STEPS.filter((step) => {
    if (seen.has(step)) return false;
    if (step === "provider" && options.providerConnected) return false;
    return true;
  });
}

export function isOnboardingRequired(onboarding: OnboardingState | undefined): boolean {
  const seen = completedOnboardingSteps(onboarding);
  return ONBOARDING_STEPS.some((step) => !seen.has(step));
}

export function mergeCompletedOnboardingSteps(
  previous: OnboardingState | undefined,
  finishedSteps: readonly OnboardingStepId[],
  options: { includeSkippedProvider?: boolean } = {},
): OnboardingStepId[] {
  const seen = completedOnboardingSteps(previous);
  for (const step of finishedSteps) seen.add(step);
  if (options.includeSkippedProvider) seen.add("provider");
  return ONBOARDING_STEPS.filter((step) => seen.has(step));
}
