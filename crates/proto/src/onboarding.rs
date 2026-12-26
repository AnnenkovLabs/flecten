//! Which first-run sections a user has finished.

use serde::{Deserialize, Serialize};

use crate::str_enum;

str_enum!(OnboardingStepId { Provider = "provider", Theme = "theme", Telemetry = "telemetry" });

/// Configs with `completed: true` and no `completedSteps` finished these sections.
pub const LEGACY_COMPLETED_STEPS: [OnboardingStepId; 2] =
    [OnboardingStepId::Provider, OnboardingStepId::Telemetry];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingState {
    pub completed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_steps: Option<Vec<OnboardingStepId>>,
}

/// The finished sections, without duplicates.
pub fn completed_onboarding_steps(state: Option<&OnboardingState>) -> Vec<OnboardingStepId> {
    let steps: &[OnboardingStepId] = match state {
        Some(OnboardingState {
            completed_steps: Some(steps),
            ..
        }) => steps,
        Some(state) if state.completed => &LEGACY_COMPLETED_STEPS,
        _ => &[],
    };
    OnboardingStepId::ALL
        .iter()
        .copied()
        .filter(|step| steps.contains(step))
        .collect()
}

/// The sections still to show, in order.
pub fn pending_onboarding_steps(
    state: Option<&OnboardingState>,
    provider_connected: bool,
    force_full: bool,
) -> Vec<OnboardingStepId> {
    if force_full {
        return OnboardingStepId::ALL.to_vec();
    }
    let seen = completed_onboarding_steps(state);
    OnboardingStepId::ALL
        .iter()
        .copied()
        .filter(|step| !seen.contains(step))
        .filter(|step| !(provider_connected && *step == OnboardingStepId::Provider))
        .collect()
}

pub fn is_onboarding_required(state: Option<&OnboardingState>) -> bool {
    completed_onboarding_steps(state).len() < OnboardingStepId::ALL.len()
}

/// The finished sections after this run.
pub fn merge_completed_onboarding_steps(
    previous: Option<&OnboardingState>,
    finished: &[OnboardingStepId],
    include_skipped_provider: bool,
) -> Vec<OnboardingStepId> {
    let seen = completed_onboarding_steps(previous);
    OnboardingStepId::ALL
        .iter()
        .copied()
        .filter(|step| {
            seen.contains(step)
                || finished.contains(step)
                || (include_skipped_provider && *step == OnboardingStepId::Provider)
        })
        .collect()
}
