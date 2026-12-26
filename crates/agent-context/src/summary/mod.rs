//! Summaries the model writes in its own context.

mod in_context;
mod strip;
mod warm;

pub use in_context::run_in_context_compaction;
pub(crate) use warm::warm_summary;
