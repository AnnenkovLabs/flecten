//! Someone without the history looks at a result that its author calls finished.

mod review;
mod run;
mod trace;

pub use review::{Exchange, review_material};
pub use run::{FreshLookRun, RunPass, run_until_agreed};
pub use trace::WorkTrace;
