//! Text that arrives in pieces: one masking stream for each text of each session.

use fl_base::redact::RedactionStream;
use fl_events::{Event, EventKind};

use crate::leaf::{leaf, leaf_mut, same_scope};

/// Which text of a session a piece belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StreamKind {
    Message,
    Reasoning,
    /// The arguments of the tool call at this position.
    ToolCall(u64),
}

/// `None` for an event that is not a piece of a text.
pub(super) fn stream_kind(event: &Event) -> Option<StreamKind> {
    match &leaf(event).kind {
        EventKind::MessageDelta { .. } => Some(StreamKind::Message),
        EventKind::ReasoningDelta { .. } => Some(StreamKind::Reasoning),
        EventKind::ToolCallProgress { index, .. } => Some(StreamKind::ToolCall(*index)),
        _ => None,
    }
}

/// Whether both are pieces of one text.
pub(super) fn same_text(one: &Event, other: &Event) -> bool {
    let kind = stream_kind(one);
    kind.is_some() && kind == stream_kind(other) && same_scope(one, other)
}

/// The text of a piece.
pub(super) fn piece(event: &mut Event) -> Option<&mut String> {
    match &mut leaf_mut(event).kind {
        EventKind::MessageDelta { text } | EventKind::ReasoningDelta { text } => Some(text),
        EventKind::ToolCallProgress { delta, .. } => Some(delta.get_or_insert_default()),
        _ => None,
    }
}

struct LiveStream {
    /// The last piece, without its text: what is held back goes out in its shape.
    shape: Event,
    stream: RedactionStream,
}

/// The texts that are still being written.
#[derive(Default)]
pub(super) struct LiveStreams(Vec<LiveStream>);

impl LiveStreams {
    /// Replaces the text of a piece by what can be shown already.
    pub(super) fn mask(&mut self, event: &mut Event, secrets: &[String]) {
        let position = self.0.iter().position(|live| same_text(&live.shape, event));
        let Some(text) = piece(event) else { return };
        let arrived = std::mem::take(text);
        let position = position.unwrap_or_else(|| {
            self.0.push(LiveStream {
                shape: event.clone(),
                stream: RedactionStream::new(secrets),
            });
            self.0.len() - 1
        });
        let live = &mut self.0[position];
        live.shape = event.clone();
        if let Some(text) = piece(event) {
            *text = live.stream.push(&arrived);
        }
    }

    /// Ends the texts that `ends` names and gives what they still held back.
    pub(super) fn finish(&mut self, ends: &dyn Fn(&Event) -> bool) -> Vec<Event> {
        let mut rest = Vec::new();
        for mut live in self.0.extract_if(.., |live| ends(&live.shape)) {
            let text = live.stream.finish();
            if text.is_empty() {
                continue;
            }
            if let Some(shape) = piece(&mut live.shape) {
                *shape = text;
            }
            rest.push(live.shape);
        }
        rest
    }

    pub(super) fn forget(&mut self, session_id: &str) {
        self.0.retain(|live| live.shape.session_id != session_id);
    }
}
