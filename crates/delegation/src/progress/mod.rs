//! How far a task is: evidence from events, the estimate made of it, and a rare question to the
//! model.

mod estimator;
mod evidence;
mod observation;
mod pace;
mod probe;
mod proof;
mod question;
mod snapshot;
mod track;

pub use estimator::TaskProgressEstimator;
pub use evidence::{session_evidence, tool_evidence};
pub use observation::{ProgressObservation, TaskOutcome};
pub use probe::{OpenModelStream, ProgressProbe};
pub use proof::TaskGate;
pub use track::ActivityHistory;
