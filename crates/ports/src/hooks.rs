//! Commands of the user that run on events of a session.

use fl_base::{Abort, BoxFuture};
use fl_events::hooks::{HookInput, HookName, HookOutcome};

/// Runs the hooks of a session.
pub trait HookRunner: Send + Sync {
    /// Whether anything listens to the event.
    fn has(&self, event: HookName) -> bool;

    /// Runs the matching hooks and merges their answers; a failed hook is in `runs`.
    fn run(
        &self,
        event: HookName,
        input: HookInput,
        signal: Abort,
    ) -> BoxFuture<'static, HookOutcome>;
}
