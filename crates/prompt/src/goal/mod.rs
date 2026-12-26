//! The objective of a run, the signal that it is met and what to do when a request fails.

mod completion;
mod decide;
mod failure;
mod retry;
mod state;

pub use completion::{CompletionSignal, parse_completion_signal};
pub use decide::{GoalAction, GoalDecision, GoalTurnResult, should_continue};
pub use failure::{FailureFacts, RetryFailure, RetryFailureKind, classify_facts, classify_failure};
pub use retry::{CompactStage, RetryDecision, RetryPolicy, RetryPolicyOptions};
pub use state::{GoalEvidence, GoalInit, GoalSnapshot, GoalState, GoalStatus};
