//! Events of a Worker or a subagent come wrapped in events of their chat.

use fl_events::{Event, EventKind};

/// The event inside all wrappers.
pub(crate) fn leaf(event: &Event) -> &Event {
    match &event.kind {
        EventKind::WorkerEvent { event } | EventKind::SubagentEvent { event, .. } => leaf(event),
        _ => event,
    }
}

/// The event inside all wrappers, to change it.
pub(crate) fn leaf_mut(event: &mut Event) -> &mut Event {
    if !matches!(
        event.kind,
        EventKind::WorkerEvent { .. } | EventKind::SubagentEvent { .. }
    ) {
        return event;
    }
    match &mut event.kind {
        EventKind::WorkerEvent { event } | EventKind::SubagentEvent { event, .. } => {
            leaf_mut(event)
        }
        _ => unreachable!("only wrappers get here"),
    }
}

/// Whether both events come from the same session: the same wrappers around the same id.
pub(crate) fn same_scope(one: &Event, other: &Event) -> bool {
    one.session_id == other.session_id
        && match (&one.kind, &other.kind) {
            (EventKind::WorkerEvent { event: one }, EventKind::WorkerEvent { event: other }) => {
                same_scope(one, other)
            }
            (
                EventKind::SubagentEvent {
                    id: one_id,
                    event: one,
                },
                EventKind::SubagentEvent {
                    id: other_id,
                    event: other,
                },
            ) => one_id == other_id && same_scope(one, other),
            (one, other) => !is_wrapper(one) && !is_wrapper(other),
        }
}

/// Whether `event` comes from the session of `outer` or from a Worker or subagent inside it.
pub(crate) fn within(outer: &Event, event: &Event) -> bool {
    outer.session_id == event.session_id
        && match (&outer.kind, &event.kind) {
            (EventKind::WorkerEvent { event: outer }, EventKind::WorkerEvent { event }) => {
                within(outer, event)
            }
            (
                EventKind::SubagentEvent {
                    id: outer_id,
                    event: outer,
                },
                EventKind::SubagentEvent { id, event },
            ) => outer_id == id && within(outer, event),
            (outer, _) => !is_wrapper(outer),
        }
}

/// Whether `event` comes from the subagent whose end `finished` tells.
pub(crate) fn of_subagent(finished: &Event, event: &Event) -> bool {
    finished.session_id == event.session_id
        && match (&finished.kind, &event.kind) {
            (EventKind::WorkerEvent { event: finished }, EventKind::WorkerEvent { event }) => {
                of_subagent(finished, event)
            }
            (
                EventKind::SubagentEvent {
                    id: outer,
                    event: finished,
                },
                EventKind::SubagentEvent { id, event },
            ) => outer == id && of_subagent(finished, event),
            (
                EventKind::SubagentFinished { id: ended, .. },
                EventKind::SubagentEvent { id, .. },
            ) => ended == id,
            _ => false,
        }
}

fn is_wrapper(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::WorkerEvent { .. } | EventKind::SubagentEvent { .. }
    )
}
