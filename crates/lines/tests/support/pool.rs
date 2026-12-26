//! The pool that holds the chats of the lines.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use fl_base::{BoxFuture, Error, Result};
use fl_events::context_reference::ContextReference;
use fl_events::event::TitleSource;
use fl_events::storage::{EventEnvelope, ForkSessionOptions, SessionListOptions, SessionSummary};
use fl_events::{Event, EventKind, Message, RoutedCommand, ToolResult};
use fl_lines::LinesRuntime;
use fl_ports::{
    CommandReply, DeletedSession, EventListener, HistoryHold, JournalReplay, LineSessions,
    PoolUpdate, RecoveryWatch, SessionActivity, SessionHandle, SessionLogs, SessionPool,
    SessionUpdate, StampedListener, Subscription, TimedEvent,
};
use fl_proto::summary_interaction::SummaryInteraction;

use super::lock;

type Chats = HashMap<String, (Arc<dyn SessionHandle>, Subscription)>;

#[derive(Default)]
pub struct Pool {
    home: Mutex<Weak<LinesRuntime>>,
    chats: Arc<Mutex<Chats>>,
    /// Everything the window heard.
    pub events: Arc<Mutex<Vec<Event>>>,
    pub closed: Arc<Mutex<Vec<String>>>,
}

impl Pool {
    pub fn serve(&self, home: &Arc<LinesRuntime>) {
        *lock(&self.home) = Arc::downgrade(home);
    }

    pub fn result(&self, id: &str) -> Option<ToolResult> {
        let events = lock(&self.events);
        events.iter().rev().find_map(|event| match &event.kind {
            EventKind::ToolFinished { call, result } if call.id == id => Some((**result).clone()),
            _ => None,
        })
    }
}

impl SessionPool for Pool {
    fn send(&self, command: RoutedCommand) -> BoxFuture<'static, Result<CommandReply>> {
        let home = lock(&self.home).upgrade();
        let (chats, events) = (self.chats.clone(), self.events.clone());
        Box::pin(async move {
            let home = home.ok_or_else(|| Error::invalid("The runtime is gone."))?;
            let id = home.session_of(command.session_id.as_deref())?;
            let known = lock(&chats).get(&id).map(|(chat, _)| chat.clone());
            let chat = match known {
                Some(chat) => chat,
                None => {
                    let options = (home.options.session_options)(&id);
                    let chat = home.open(&id, options, Vec::new()).await?;
                    let heard = events.clone();
                    let listens = chat.subscribe(Arc::new(move |event| {
                        lock(&heard).push(event.clone());
                    }));
                    lock(&chats).insert(id, (chat.clone(), listens));
                    chat
                }
            };
            chat.send(command.command).await
        })
    }

    fn publish(&self, event: Event) {
        lock(&self.events).push(event);
    }

    fn busy(&self, session_id: &str) -> bool {
        let chats = lock(&self.chats);
        chats
            .get(session_id)
            .is_some_and(|(chat, _)| chat.is_busy())
    }

    fn close(&self, session_id: String) -> BoxFuture<'static, Result<()>> {
        let closed = lock(&self.chats).remove(&session_id);
        lock(&self.closed).push(session_id);
        Box::pin(async move {
            drop(closed);
            Ok(())
        })
    }

    fn subscribe(&self, _: EventListener) -> Subscription {
        Subscription::none()
    }

    fn subscribe_stamped(&self, _: StampedListener) -> Subscription {
        Subscription::none()
    }

    fn replay(&self, _: &str) -> JournalReplay {
        JournalReplay::default()
    }

    fn activity(&self) -> Vec<SessionActivity> {
        Vec::new()
    }

    fn is_busy(&self) -> bool {
        false
    }

    fn running(&self, session_id: &str) -> bool {
        self.busy(session_id)
    }

    fn waits_for(&self, _: &str) -> bool {
        false
    }

    fn focused(&self) -> Option<String> {
        None
    }

    fn history(&self) -> Vec<Message> {
        Vec::new()
    }

    fn update(&self, _: PoolUpdate) {}

    fn update_session(&self, _: &str, _: SessionUpdate) {}

    fn flush(&self, _: Option<String>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn hold_history(&self, _: String) -> BoxFuture<'static, Result<Box<dyn HistoryHold>>> {
        Box::pin(async { Err(Error::invalid("No history.")) })
    }

    fn begin_recovery(&self) -> Box<dyn RecoveryWatch> {
        struct Untouched;
        impl RecoveryWatch for Untouched {
            fn untouched(&self, _: &str) -> bool {
                true
            }
        }
        Box::new(Untouched)
    }

    fn resume(
        &self,
        _: String,
        _: String,
        _: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> BoxFuture<'static, Result<bool>> {
        Box::pin(async { Ok(false) })
    }

    fn receive_summary_interaction(&self, _: &str, _: &str, _: SummaryInteraction) {}

    fn take_summary_context(&self, _: &str) -> Option<ContextReference> {
        None
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

/// Journals that are always empty.
pub struct Logs;

fn absent<T: Send + 'static>() -> BoxFuture<'static, Result<T>> {
    Box::pin(async { Err(Error::invalid("No such session.")) })
}

impl SessionLogs for Logs {
    fn persist(&self, _: Event) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn envelopes<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<EventEnvelope>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn read<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<TimedEvent>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn list(&self, _: SessionListOptions) -> BoxFuture<'_, Result<Vec<SessionSummary>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn rename<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: TitleSource,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        absent()
    }

    fn delete<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<DeletedSession>> {
        absent()
    }

    fn fork<'a>(
        &'a self,
        _: &'a str,
        _: ForkSessionOptions,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        absent()
    }

    fn indexed(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn close<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
