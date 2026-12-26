//! Runs the tool calls of a model: permissions, hooks, locks, reads ahead of time, and the guards
//! that notice when a run goes in circles.

mod authorize;
mod execute;
mod external;
mod hooks;
mod path_locks;
mod paths;
mod recheck;
mod reflection;
mod repeat;
mod request;
mod results;
mod review;
mod run_guards;
mod shadow;
mod shell_risk;
mod speculative;
mod stuck;

pub use execute::{
    FinishedCall, PersistToolStart, RemainingCriteria, ToolBatch, ToolExecution, execute_calls,
};
pub use repeat::{CommandRepeatTracker, HARD_FAILURE_REPEAT_LIMIT, RepeatHit};
pub use request::permission_request;
pub use run_guards::{OnStuck, RunGuards};
pub use shadow::{ShadowVerifier, run_check};
pub use speculative::SpeculativeReadDispatcher;
