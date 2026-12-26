//! Subagents that a dead process left at work.

use fl_events::{Event, EventKind};
use fl_proto::subagents::{SubagentResult, SubagentUsage};
use indexmap::IndexMap;

/// The end of each subagent that never had one: those of the chat, then those of its Worker.
pub(super) fn interrupted_subagents(session_id: &str, events: &[Event]) -> Vec<Event> {
    let mut of_chat = IndexMap::new();
    let mut of_worker = IndexMap::new();
    for stored in events {
        match &stored.kind {
            EventKind::WorkerEvent { event } => note(&mut of_worker, event),
            _ => note(&mut of_chat, stored),
        }
    }
    let of_chat = of_chat
        .into_keys()
        .map(|id| Event::new(session_id, stopped(id)));
    let of_worker = of_worker.into_iter().map(|(id, worker)| {
        let event = Box::new(Event::new(worker, stopped(id)));
        Event::new(session_id, EventKind::WorkerEvent { event })
    });
    of_chat.chain(of_worker).collect()
}

fn note<'a>(open: &mut IndexMap<&'a str, &'a str>, event: &'a Event) {
    match &event.kind {
        EventKind::SubagentStarted { subagent } => {
            open.insert(&subagent.id, &event.session_id);
        }
        EventKind::SubagentFinished { id, .. } => {
            open.shift_remove(id.as_str());
        }
        _ => {}
    }
}

fn stopped(id: &str) -> EventKind {
    let result = SubagentResult {
        ok: false,
        summary: "Subagent process stopped before completion.".into(),
        data: None,
        error: Some("Agent process stopped while this subagent was running.".into()),
        usage: SubagentUsage::default(),
    };
    EventKind::SubagentFinished {
        id: id.into(),
        result: Box::new(result),
        cancelled: true,
    }
}
