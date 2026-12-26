//! Writes the events and the queue of a session to disk in the order they came.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fl_base::{BoxFuture, Error, Result};
use fl_events::queue::SerializedQueue;
use fl_events::{Event, EventKind};
use fl_ports::{PersistEvent, SaveQueue};
use fl_proto::session_state::SessionPhase;
use tokio::sync::{mpsc, oneshot};

/// Whether an event belongs in the journal. A finished message replaces its deltas; structural
/// positions stay.
pub fn is_persistent_event(event: &Event) -> bool {
    match &event.kind {
        EventKind::WorkerEvent { event } | EventKind::SubagentEvent { event, .. } => {
            is_persistent_event(event)
        }
        EventKind::SessionState { state } => {
            state.phase != SessionPhase::Writing || state.stop_requested == Some(true)
        }
        EventKind::MessageDelta { .. }
        | EventKind::ReasoningDelta { .. }
        | EventKind::ToolCallProgress { .. } => false,
        _ => true,
    }
}

type Done = oneshot::Sender<Result<()>>;

enum Work {
    Targets(Option<PersistEvent>, Option<SaveQueue>),
    Event(Box<Event>),
    Queue(String, SerializedQueue, Done),
    Flush(Done),
}

/// The writer of a session. A queue without a message reaches the disk only after the event that
/// says where the message went, so a message is never lost between them.
pub struct SessionPersistence {
    work: mpsc::UnboundedSender<Work>,
    saves_queue: AtomicBool,
}

impl SessionPersistence {
    /// `on_error` hears of a failed write once, and again only after a write succeeded.
    pub fn new(
        on_event: Option<PersistEvent>,
        save_queue: Option<SaveQueue>,
        on_error: Arc<dyn Fn(Error) + Send + Sync>,
    ) -> Self {
        let (work, incoming) = mpsc::unbounded_channel();
        let saves_queue = save_queue.is_some();
        let writer = Writer {
            on_event,
            save_queue,
            on_error,
            backlog: VecDeque::new(),
            failing: false,
        };
        fl_base::task::spawn("session journal", Box::pin(writer.run(incoming)));
        Self {
            work,
            saves_queue: AtomicBool::new(saves_queue),
        }
    }

    /// Everything from now on goes to these writers.
    pub fn write_to(&self, on_event: Option<PersistEvent>, save_queue: Option<SaveQueue>) {
        self.saves_queue
            .store(save_queue.is_some(), Ordering::Relaxed);
        let _ = self.work.send(Work::Targets(on_event, save_queue));
    }

    /// Writes an event after everything that came before it.
    pub fn event(&self, event: Event) {
        let _ = self.work.send(Work::Event(Box::new(event)));
    }

    /// Writes the queue of a session.
    pub fn queue(
        &self,
        session_id: &str,
        snapshot: SerializedQueue,
    ) -> BoxFuture<'static, Result<()>> {
        if !self.saves_queue.load(Ordering::Relaxed) {
            return Box::pin(async { Ok(()) });
        }
        self.request(|done| Work::Queue(session_id.to_owned(), snapshot, done))
    }

    /// Ends when everything so far is written; fails while a write fails.
    pub fn flush(&self) -> BoxFuture<'static, Result<()>> {
        self.request(Work::Flush)
    }

    fn request(&self, work: impl FnOnce(Done) -> Work) -> BoxFuture<'static, Result<()>> {
        let (done, written) = oneshot::channel();
        let _ = self.work.send(work(done));
        Box::pin(async move {
            written
                .await
                .unwrap_or_else(|_| Err(Error::internal("The session journal stopped.")))
        })
    }
}

enum Write {
    Event(Box<Event>),
    Queue(String, SerializedQueue),
}

struct Writer {
    on_event: Option<PersistEvent>,
    save_queue: Option<SaveQueue>,
    on_error: Arc<dyn Fn(Error) + Send + Sync>,
    /// What is not on disk yet. A failed write stays at the front and is tried again with the next
    /// one, so the journal has no holes.
    backlog: VecDeque<Write>,
    failing: bool,
}

impl Writer {
    async fn run(mut self, mut incoming: mpsc::UnboundedReceiver<Work>) {
        while let Some(work) = incoming.recv().await {
            let done = match work {
                Work::Targets(on_event, save_queue) => {
                    self.on_event = on_event;
                    self.save_queue = save_queue;
                    continue;
                }
                Work::Event(event) => {
                    self.backlog.push_back(Write::Event(event));
                    None
                }
                Work::Queue(session_id, snapshot, done) => {
                    self.backlog.push_back(Write::Queue(session_id, snapshot));
                    Some(done)
                }
                Work::Flush(done) => Some(done),
            };
            let result = self.write_all().await;
            if let Some(done) = done {
                let _ = done.send(result);
            }
        }
    }

    async fn write_all(&mut self) -> Result<()> {
        while let Some(next) = self.backlog.front() {
            let result = match (next, &self.on_event, &self.save_queue) {
                (Write::Event(event), Some(write), _) => write((**event).clone()).await,
                (Write::Queue(session_id, queue), _, Some(save)) => {
                    save(session_id.clone(), queue.clone()).await
                }
                _ => Ok(()),
            };
            if let Err(error) = result {
                if !std::mem::replace(&mut self.failing, true) {
                    (self.on_error)(error.clone());
                }
                return Err(error);
            }
            self.failing = false;
            self.backlog.pop_front();
        }
        Ok(())
    }
}
