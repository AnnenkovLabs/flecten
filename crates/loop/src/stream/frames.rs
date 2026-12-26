//! Joins the pieces of an answer into display frames.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::task;
use fl_events::EventKind;
use fl_ports::EventSink;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// One display frame: more updates of text per second are invisible and only cost CPU.
const FRAME: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Channel {
    Text,
    Reasoning,
}

#[derive(Default)]
struct State {
    pending: Option<(Channel, String)>,
    last_flush: Option<Instant>,
    timer: Option<JoinHandle<()>>,
    has_shown: bool,
}

/// The first piece after a quiet frame leaves at once, so the first word is never late; pieces
/// inside the frame become one event. Any other event sends the waiting text first, so the order
/// stays as it was.
pub(super) struct DeltaFrames {
    emit: EventSink,
    state: Mutex<State>,
}

impl DeltaFrames {
    pub fn new(emit: EventSink) -> Arc<Self> {
        Arc::new(Self {
            emit,
            state: Mutex::default(),
        })
    }

    pub fn sink(self: &Arc<Self>) -> EventSink {
        let frames = self.clone();
        Arc::new(move |event| frames.push(event))
    }

    pub fn push(self: &Arc<Self>, event: EventKind) {
        let mut state = self.state();
        let (channel, text) = match event {
            EventKind::MessageDelta { text } => (Channel::Text, text),
            EventKind::ReasoningDelta { text } => (Channel::Reasoning, text),
            event => {
                self.flush_now(&mut state);
                state.has_shown |= matches!(event, EventKind::ToolCallProgress { .. });
                (self.emit)(event);
                return;
            }
        };
        state.has_shown = true;
        if state
            .pending
            .as_ref()
            .is_some_and(|(waiting, _)| *waiting != channel)
        {
            self.flush_now(&mut state);
        }
        if let Some((_, waiting)) = &mut state.pending {
            waiting.push_str(&text);
            return;
        }
        let rest = state
            .last_flush
            .map_or(Duration::ZERO, |last| FRAME.saturating_sub(last.elapsed()));
        if rest.is_zero() {
            state.last_flush = Some(Instant::now());
            (self.emit)(event_of(channel, text));
            return;
        }
        state.pending = Some((channel, text));
        let frames = self.clone();
        state.timer = Some(task::spawn(
            "display frame",
            Box::pin(async move {
                tokio::time::sleep(rest).await;
                frames.flush();
            }),
        ));
    }

    /// Sends the text that waits for its frame.
    pub fn flush(&self) {
        self.flush_now(&mut self.state());
    }

    /// Whether a part of the answer reached the UI, so another attempt has to clear it first.
    pub fn has_shown(&self) -> bool {
        self.state().has_shown
    }

    // The lock is held while an event leaves: the timer and the stream must not change places.
    fn flush_now(&self, state: &mut State) {
        if let Some(timer) = state.timer.take() {
            timer.abort();
        }
        if let Some((channel, text)) = state.pending.take() {
            state.last_flush = Some(Instant::now());
            (self.emit)(event_of(channel, text));
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn event_of(channel: Channel, text: String) -> EventKind {
    match channel {
        Channel::Text => EventKind::MessageDelta { text },
        Channel::Reasoning => EventKind::ReasoningDelta { text },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames() -> (Arc<DeltaFrames>, Arc<Mutex<Vec<EventKind>>>) {
        let events: Arc<Mutex<Vec<EventKind>>> = Arc::default();
        let seen = events.clone();
        let emit: EventSink = Arc::new(move |event| seen.lock().unwrap().push(event));
        (DeltaFrames::new(emit), events)
    }

    fn text(text: &str) -> EventKind {
        EventKind::MessageDelta { text: text.into() }
    }

    fn reasoning(text: &str) -> EventKind {
        EventKind::ReasoningDelta { text: text.into() }
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_piece_leaves_at_once_and_the_rest_of_the_frame_is_joined() {
        let (frames, events) = frames();
        for piece in ["a", "b", "c"] {
            frames.push(text(piece));
        }
        assert_eq!(*events.lock().unwrap(), [text("a")]);
        tokio::time::sleep(Duration::from_millis(17)).await;
        assert_eq!(*events.lock().unwrap(), [text("a"), text("bc")]);
        tokio::time::sleep(Duration::from_millis(17)).await;
        frames.push(text("d"));
        assert_eq!(events.lock().unwrap().len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn other_events_and_the_other_channel_keep_their_place() {
        let (frames, events) = frames();
        frames.push(reasoning("1"));
        frames.push(reasoning("2"));
        frames.push(text("a"));
        frames.push(EventKind::MessageStarted);
        frames.push(text("b"));
        assert!(frames.has_shown());
        frames.flush();
        assert_eq!(
            *events.lock().unwrap(),
            [
                reasoning("1"),
                reasoning("2"),
                text("a"),
                EventKind::MessageStarted,
                text("b"),
            ]
        );
    }
}
