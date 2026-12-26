//! Whether a run goes on after a turn.

use fl_base::strings::trim;
use serde::Serialize;

use super::state::{GoalEvidence, GoalState, GoalStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GoalAction {
    Continue,
    Finish,
    Ask,
    Blocked,
}

/// What a turn said about the goal.
#[derive(Debug, Clone, Default)]
pub struct GoalTurnResult {
    pub complete: bool,
    pub summary: Option<String>,
    pub blocked: bool,
    pub requires_user: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalDecision {
    pub action: GoalAction,
    pub reason: String,
}

/// What the run does after a turn; a completion signal marks the goal met.
pub fn should_continue(state: &mut GoalState, last: Option<&GoalTurnResult>) -> GoalDecision {
    let decide = |action, reason: &str| GoalDecision {
        action,
        reason: reason.to_owned(),
    };
    match state.status {
        GoalStatus::Met => return decide(GoalAction::Finish, "goal is already met"),
        GoalStatus::Blocked => {
            let reason = state.blocked_reason.as_deref().unwrap_or("goal is blocked");
            return decide(GoalAction::Blocked, reason);
        }
        GoalStatus::Paused => {
            return decide(
                GoalAction::Ask,
                "goal is paused and needs the user to resume it",
            );
        }
        GoalStatus::Active => {}
    }
    if let Some(last) = last {
        if last.complete {
            let summary = last
                .summary
                .as_deref()
                .map(trim)
                .filter(|text| !text.is_empty());
            // The evidence is not blank and names no criterion, so it cannot be refused.
            let _ = state.mark_met(summary.map(GoalEvidence::from));
            return decide(GoalAction::Finish, "completion signal received");
        }
        let reason = last.reason.as_deref();
        if last.blocked {
            return decide(
                GoalAction::Blocked,
                reason.unwrap_or("turn reported a blocker"),
            );
        }
        if last.requires_user {
            return decide(
                GoalAction::Ask,
                reason.unwrap_or("turn needs a user decision"),
            );
        }
    }
    if state.is_budget_exhausted() {
        state.mark_blocked(Some("goal budget is exhausted".to_owned()));
        return decide(GoalAction::Blocked, "goal budget is exhausted");
    }
    let remaining = state.remaining_criteria().len();
    if remaining > 0 {
        return GoalDecision {
            action: GoalAction::Continue,
            reason: format!("{remaining} acceptance criteria remain"),
        };
    }
    if state.has_criteria() {
        decide(GoalAction::Finish, "all acceptance criteria have evidence")
    } else {
        decide(GoalAction::Finish, "goal has no acceptance criteria")
    }
}
