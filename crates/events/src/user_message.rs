//! Which events are words of a person.

use fl_proto::actor::is_human;

use crate::event::RunRole;
use crate::{Event, EventKind};

/// True for words a person sent, not for what the harness, a Twin or another chat wrote.
pub fn is_user_message(event: &Event) -> bool {
    match &event.kind {
        EventKind::SessionStarted(started) => {
            let own = |flag: Option<bool>| flag != Some(true);
            own(started.internal)
                && own(started.resumed)
                && own(started.continuation)
                && is_human(started.actor)
                && started.role != Some(RunRole::Worker)
        }
        EventKind::SteerApplied(steer) => is_human(steer.actor),
        _ => false,
    }
}
