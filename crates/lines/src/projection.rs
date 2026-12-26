//! The chat of a line as the person sees it.

use std::collections::HashMap;

use fl_atlas::lines::{Journal, Say};
use fl_events::{Event, EventKind};
use serde_json::json;

use crate::delivery::receipt;
use crate::line::Line;
use crate::lock;

/// Turns events of the chat into what the window gets: the own words of the model stay private, and
/// each `say` carries what became of it.
pub struct Projection(HashMap<String, (Say, Journal)>);

impl Projection {
    /// The messages of the line so far.
    pub fn new(line: &Line) -> Self {
        let book = lock(&line.book);
        let says = book.journal.iter().flat_map(|entry| {
            let says = entry.says.iter();
            says.map(move |say| (say.id.clone(), (say.clone(), entry.clone())))
        });
        Self(says.collect())
    }

    /// The event for the window; nothing for the pieces of an answer that is still written.
    pub fn apply(&self, mut event: Event) -> Option<Event> {
        match &mut event.kind {
            EventKind::MessageDelta { .. }
            | EventKind::ReasoningDelta { .. }
            | EventKind::ToolCallProgress { .. } => return None,
            EventKind::MessageFinished(message) => message.private = Some(true),
            EventKind::ToolFinished { call, result } if call.name == "say" => {
                if let Some((say, entry)) = self.0.get(&call.id) {
                    let mut row = entry.entry.clone();
                    row.tool_call_id = Some(say.id.clone());
                    let row = say.result.proactive.then(|| json!({ "journal": row }));
                    **result = receipt(&say.result, row, say.args.done);
                }
            }
            _ => {}
        }
        Some(event)
    }
}
