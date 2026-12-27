//! The chat session of a line.

use fl_events::UsagePrice;
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::event::MessageOrigin;
use fl_events::{Command, Event, EventKind, Message};
use fl_ports::{
    CommandReply, EventListener, LineSessions, SessionHandle, SessionOptions, SessionPeek,
    SessionUpdate, SteeringMessage, Subscription, TimedEvent,
};
use fl_proto::reasoning_effort::ReasoningEffort;

use crate::line::Line;
use crate::lock;
use crate::model::{Wanted, configure, target};
use crate::requests::{Approval, Pending};
use crate::runtime::LinesRuntime;
use crate::tools::line_tools;
use crate::voice_provider::VoiceProvider;

/// Errors after which another provider may still answer.
const PROVIDER_ERRORS: [&str; 2] = ["provider_failed", "provider_limit"];
/// Tools of a line whose approvals the person answers in the inbox.
const ASKS_ITSELF: [&str; 2] = ["github", "desktop"];

impl Line {
    /// Adds to an event what only the line knows of it.
    fn mark(&self, event: &Event) -> Option<Event> {
        let mut event = event.clone();
        let queue_id = match &event.kind {
            EventKind::MessageFinished(message) => {
                let mut message = message.clone();
                message.private = Some(true);
                event.kind = EventKind::MessageFinished(message);
                return Some(event);
            }
            EventKind::SessionStarted(started) => started.queue_id.clone(),
            EventKind::SteerApplied(steer) => steer.queue_id.clone(),
            _ => return None,
        };
        let entry = {
            let book = lock(&self.book);
            let id = queue_id.or_else(|| book.current.clone())?;
            let mut rows = book.journal.iter().rev();
            rows.find(|entry| entry.entry.id == id).cloned()?
        };
        let origin = Some(MessageOrigin::Person(entry.origin?));
        let message_id = Some(entry.entry.id);
        match &mut event.kind {
            EventKind::SessionStarted(started) => {
                started.origin = origin;
                started.context = entry.context;
                started.channel = entry.channel;
                started.message_id = message_id;
            }
            EventKind::SteerApplied(steer) => {
                steer.origin = origin;
                steer.context = entry.context;
                steer.channel = entry.channel;
                steer.message_id = message_id;
            }
            _ => return None,
        }
        Some(event)
    }

    /// Keeps the inbox, the journal and the memory in step with the chat.
    fn hear(self: &Arc<Self>, event: &Event) {
        // The line's own runs carry no id of a queued message.
        match &event.kind {
            EventKind::SessionStarted(started) => {
                if let Some(queue_id) = &started.queue_id {
                    self.adopt(queue_id);
                }
            }
            EventKind::SessionFinished { result } => return self.release(result.stop_reason),
            _ => {}
        }
        let inbox = &self.home.inbox;
        let (queue_id, time) = match &event.kind {
            EventKind::QuestionRequested { question } => {
                let question = question.clone();
                return inbox.add(self, &Pending::Question { question }, None);
            }
            EventKind::QuestionResolved { resolution } => {
                return inbox.clear(self, &self.session_id, Some(&resolution.id));
            }
            EventKind::ApprovalRequested { approval } => {
                if ASKS_ITSELF.contains(&approval.tool.as_str()) {
                    let approval = Approval::from(&**approval);
                    inbox.add(self, &Pending::Approval { approval }, None);
                }
                return;
            }
            EventKind::ApprovalResolved { id, .. } => {
                return inbox.clear(self, &self.session_id, Some(id));
            }
            EventKind::ContextCompacted(_) => return self.memory.compact(),
            EventKind::Error(error) => {
                if PROVIDER_ERRORS.contains(&error.code.as_str()) {
                    self.voice.provider_failed();
                }
                return;
            }
            EventKind::SessionStarted(started) => (&started.queue_id, &started.time),
            EventKind::SteerApplied(steer) => (&steer.queue_id, &steer.time),
            _ => return,
        };
        {
            let mut book = lock(&self.book);
            let id = queue_id.clone().or_else(|| book.current.clone());
            let entry = id.and_then(|id| book.entry_mut(&id));
            if let Some(entry) = entry.filter(|entry| entry.origin.is_some()) {
                entry.sent_at = time.as_ref().map(|time| time.sent_at);
            }
        }
        if matches!(event.kind, EventKind::SessionStarted(_)) {
            self.voice.has_started();
        }
    }

    /// The options of the next turn: settings, memory and tools as they are now.
    async fn chat_options(self: &Arc<Self>, base: &SessionOptions) -> Result<SessionOptions> {
        let options = &self.home.options;
        let (wanted, chosen) = {
            let line = &lock(&self.book).line;
            match self.voice.uses_fallback() {
                true => (line.fallback_model.clone().map(Wanted::Id), None),
                false => {
                    let chosen = line.model.as_ref().and_then(|model| model.reasoning);
                    (line.model.clone().map(Wanted::Choice), chosen)
                }
            }
        };
        let config = target(&(options.config)(), wanted);
        let mut next = configure(base, &config, &*options.models);
        // The person waits for every step here. Unless they chose more, deep thinking belongs to the
        // tasks.
        next.reasoning = Some(match (chosen, next.reasoning) {
            (Some(chosen), _) => chosen,
            (None, Some(ReasoningEffort::None)) => ReasoningEffort::None,
            _ => ReasoningEffort::Low,
        });
        next.provider = VoiceProvider::new(self.clone(), next.provider);
        next.system = self.memory.prompt(&base.cwd).await?.into();
        next.tools = line_tools(self, base, None).await?;
        let line = self.clone();
        next.take_notices = Some(Arc::new(move || {
            let (notes, saving) = line.memory.notices();
            Box::pin(async move {
                // The notes are told either way; the journal is written again with the next change.
                let _ = saving.await;
                let message = |text| SteeringMessage {
                    text,
                    notice: true,
                    ..SteeringMessage::default()
                };
                notes.into_iter().map(message).collect()
            })
        }));
        if let Some(keep) = next.on_event.take() {
            let line = self.clone();
            next.on_event = Some(Arc::new(move |event| {
                let marked = line.mark(&event);
                keep(marked.unwrap_or(event))
            }));
        }
        Ok(next)
    }
}

/// The session of a line. It reads its settings anew at every turn, so changes from outside do not
/// reach it.
struct LineChat {
    line: Arc<Line>,
    base: Arc<SessionOptions>,
    inner: Arc<dyn SessionHandle>,
    _hears: Subscription,
}

impl SessionHandle for LineChat {
    fn send(&self, command: Command) -> BoxFuture<'static, Result<CommandReply>> {
        let inner = self.inner.clone();
        if !matches!(command, Command::Run(_)) {
            return inner.send(command);
        }
        let (line, base) = (self.line.clone(), self.base.clone());
        Box::pin(async move {
            let next = line.chat_options(&base).await?;
            inner.update(Box::new(move |options| *options = next));
            inner.send(command).await
        })
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        let line = self.line.clone();
        self.inner
            .subscribe(Arc::new(move |event| match line.mark(event) {
                Some(marked) => listener(&marked),
                None => listener(event),
            }))
    }

    fn update(&self, _change: SessionUpdate) {}

    fn is_busy(&self) -> bool {
        self.inner.is_busy()
    }

    fn is_running(&self) -> bool {
        self.inner.is_running()
    }

    fn peek(&self) -> SessionPeek {
        self.inner.peek()
    }

    fn waits_for(&self, approval_id: &str) -> bool {
        self.inner.waits_for(approval_id)
    }

    fn session_id(&self) -> Option<String> {
        self.inner.session_id()
    }

    fn history(&self) -> Vec<Message> {
        self.inner.history()
    }

    fn account_usage(&self, receipt: Event, price: UsagePrice) {
        self.inner.account_usage(receipt, price);
    }

    fn append_history(&self, messages: Vec<Message>) {
        self.inner.append_history(messages);
    }

    fn flush(&self) -> BoxFuture<'static, Result<()>> {
        self.inner.flush()
    }

    fn settled(&self) -> BoxFuture<'static, ()> {
        self.inner.settled()
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        self.inner.dispose()
    }
}

impl LineSessions for LinesRuntime {
    fn session_of(&self, session_id: Option<&str>) -> Result<String> {
        Ok(self.by_session(session_id)?.session_id.clone())
    }

    fn open(
        &self,
        session_id: &str,
        options: SessionOptions,
        events: Vec<TimedEvent>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>> {
        let line = self.by_session(Some(session_id));
        let sessions = self.options.sessions.clone();
        Box::pin(async move {
            let line = line?;
            let first = line.chat_options(&options).await?;
            let inner = sessions.open(first, events).await?;
            let hears = {
                let line = line.clone();
                inner.subscribe(Arc::new(move |event| line.hear(event)))
            };
            let chat: Arc<dyn SessionHandle> = Arc::new(LineChat {
                line,
                base: Arc::new(options),
                inner,
                _hears: hears,
            });
            Ok(chat)
        })
    }
}
