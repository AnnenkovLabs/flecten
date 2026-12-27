//! A pool of chats that run nothing, and the ports around it.

mod project;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::paths::session_paths;
use fl_base::time::{iso, now_ms};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::HarnessConfig;
use fl_events::command::RunCommand;
use fl_events::context_reference::ContextReference;
use fl_events::event::{MessageFinished, SessionStarted, TitleSource};
use fl_events::storage::{EventEnvelope, ForkSessionOptions, SessionListOptions, SessionSummary};

use fl_events::{
    Command, Event, EventKind, Message, RoutedCommand, RunResult, RunStopReason, Usage,
};
use fl_ports::*;
use fl_proto::model_choice::{ModelChoice, ModelSelected};
use fl_proto::summary_interaction::SummaryInteraction;
use serde_json::json;
use tokio::sync::oneshot;

pub use project::*;

pub const MINUTE: i64 = 60_000;

pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Polls until it holds.
pub async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..2_000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out: {what}");
}

pub fn summary(id: &str) -> SessionSummary {
    SessionSummary {
        id: id.to_owned(),
        title: format!("Chat {id}"),
        custom_title: None,
        project: "p".to_owned(),
        created_at: iso(now_ms() - 30 * MINUTE),
        updated_at: iso(now_ms() - MINUTE),
        stop_reason: None,
        running: None,
        interrupted: None,
        message_count: 1,
        tokens: None,
        last_prompt: String::new(),
        started_by: None,
        attention: None,
        moved: None,
    }
}

/// How a run of the pool goes.
#[derive(Clone)]
pub enum Play {
    /// It ends at once, with this summary.
    Ends(RunStopReason, String),
    /// It goes on until `finish`.
    Works,
    /// It never starts.
    Refused(Error),
}

pub struct State {
    pub cwd: PathBuf,
    pub play: Mutex<Play>,
    pub sent: Mutex<Vec<RoutedCommand>>,
    pub published: Mutex<Vec<Event>>,
    pub busy: Mutex<HashSet<String>>,
    pub journals: Mutex<HashMap<String, Vec<TimedEvent>>>,
    pub chats: Mutex<Vec<SessionSummary>>,
    pub direct: Mutex<Vec<String>>,
    pub renamed: Mutex<Vec<(String, String)>>,
    config: Arc<HarnessConfig>,
    pub peeks: Mutex<HashMap<String, SessionPeek>>,
    open: Mutex<HashMap<String, oneshot::Sender<RunResult>>>,
    listeners: Mutex<BTreeMap<u64, EventListener>>,
}

/// The pool, the journals, the models and the names of one folder.
#[derive(Clone)]
pub struct Fake(pub Arc<State>);

pub fn result(chat: &str, reason: RunStopReason, summary: &str) -> RunResult {
    RunResult {
        session_id: chat.to_owned(),
        pass: reason == RunStopReason::Done,
        stop_reason: reason,
        summary: summary.to_owned(),
        turns: 1,
        usage: Usage::default(),
        budget: None,
    }
}

impl Fake {
    pub fn new(cwd: &Path, config: Arc<HarnessConfig>) -> Self {
        Self(Arc::new(State {
            cwd: cwd.to_owned(),
            play: Mutex::new(Play::Works),
            sent: Mutex::default(),
            published: Mutex::default(),
            busy: Mutex::default(),
            journals: Mutex::default(),
            chats: Mutex::default(),
            direct: Mutex::default(),
            renamed: Mutex::default(),
            config,
            peeks: Mutex::default(),
            open: Mutex::default(),
            listeners: Mutex::default(),
        }))
    }

    pub fn emit(&self, chat: &str, kind: EventKind) {
        let event = Event::new(chat, kind);
        self.note(event.clone());
        let listeners: Vec<EventListener> = lock(&self.0.listeners).values().cloned().collect();
        listeners.iter().for_each(|listener| listener(&event));
    }

    pub fn note(&self, event: Event) {
        let timed = TimedEvent {
            event: event.clone(),
            timestamp: Some(now_ms()),
        };
        lock(&self.0.journals)
            .entry(event.session_id)
            .or_default()
            .push(timed);
    }

    /// The runs sent so far, with their chats.
    pub fn runs(&self) -> Vec<(String, RunCommand)> {
        let sent = lock(&self.0.sent);
        let run = |routed: &RoutedCommand| match &routed.command {
            Command::Run(run) => Some((routed.session_id.clone()?, (**run).clone())),
            _ => None,
        };
        sent.iter().filter_map(run).collect()
    }

    /// Adds a chat with a journal, as one the user started.
    pub fn chat(&self, id: &str, prompt: &str) {
        self.make(id);
        self.note(started(id, prompt));
    }

    fn make(&self, id: &str) {
        let path = session_paths(&self.0.cwd, id).unwrap().events;
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
        let mut chats = lock(&self.0.chats);
        if !chats.iter().any(|chat| chat.id == id) {
            chats.push(summary(id));
        }
    }

    /// Ends a run that works, with the last words of the chat.
    pub fn finish(&self, chat: &str, reason: RunStopReason, text: &str) {
        if !text.is_empty() {
            let message = MessageFinished {
                text: text.to_owned(),
                ..Default::default()
            };
            self.note(Event::new(
                chat,
                EventKind::MessageFinished(Box::new(message)),
            ));
        }
        lock(&self.0.busy).remove(chat);
        let result = result(chat, reason, "");
        self.emit(
            chat,
            EventKind::SessionFinished {
                result: Box::new(result.clone()),
            },
        );
        if let Some(open) = lock(&self.0.open).remove(chat) {
            let _ = open.send(result);
        }
    }
}

pub fn started(chat: &str, prompt: &str) -> Event {
    let run = SessionStarted {
        prompt: prompt.to_owned(),
        ..Default::default()
    };
    Event::new(chat, EventKind::SessionStarted(Box::new(run)))
}

async fn run(fake: Fake, chat: String, run: RunCommand) -> Result<CommandReply> {
    let play = lock(&fake.0.play).clone();
    if let Play::Refused(error) = play {
        return Err(error);
    }
    fake.make(&chat);
    if matches!(play, Play::Works) {
        lock(&fake.0.busy).insert(chat.clone());
    }
    let (tell, ended) = oneshot::channel();
    lock(&fake.0.open).insert(chat.clone(), tell);
    let begun = SessionStarted {
        provider: "test".to_owned(),
        model: "led".to_owned(),
        prompt: run.prompt,
        contexts: run.contexts,
        internal: Some(run.internal),
        actor: run.actor,
        orchestrator: run.orchestrator,
        ..Default::default()
    };
    fake.emit(&chat, EventKind::SessionStarted(Box::new(begun)));
    let result = match play {
        Play::Ends(reason, summary) => result(&chat, reason, &summary),
        _ => ended
            .await
            .map_err(|_| Error::internal("the pool is gone"))?,
    };
    Ok(CommandReply::Run(Box::new(result)))
}

impl SessionPool for Fake {
    fn send(&self, routed: RoutedCommand) -> BoxFuture<'static, Result<CommandReply>> {
        let chat = routed.session_id.clone().unwrap_or_default();
        lock(&self.0.sent).push(routed.clone());
        match routed.command {
            Command::Run(command) => Box::pin(run(self.clone(), chat, *command)),
            command => {
                if matches!(command, Command::Stop { .. }) {
                    self.finish(&chat, RunStopReason::Stopped, "");
                }
                Box::pin(async { Ok(CommandReply::Json(json!({}))) })
            }
        }
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        lock(&self.0.listeners).insert(id, listener);
        let state = Arc::clone(&self.0);
        Subscription::new(Box::new(move || drop(lock(&state.listeners).remove(&id))))
    }

    fn publish(&self, event: Event) {
        lock(&self.0.published).push(event);
    }

    fn activity(&self) -> Vec<SessionActivity> {
        let peeks = lock(&self.0.peeks).clone().into_iter();
        peeks
            .map(|(session_id, peek)| SessionActivity { session_id, peek })
            .collect()
    }

    fn busy(&self, chat: &str) -> bool {
        lock(&self.0.busy).contains(chat)
    }

    fn running(&self, chat: &str) -> bool {
        self.busy(chat)
    }

    fn is_busy(&self) -> bool {
        !lock(&self.0.busy).is_empty()
    }

    fn flush(&self, _: Option<String>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn close(&self, chat: String) -> BoxFuture<'static, Result<()>> {
        lock(&self.0.busy).remove(&chat);
        Box::pin(async { Ok(()) })
    }

    fn subscribe_stamped(&self, _: StampedListener) -> Subscription {
        unreachable!()
    }

    fn replay(&self, _: &str) -> JournalReplay {
        unreachable!()
    }

    fn waits_for(&self, _: &str) -> bool {
        unreachable!()
    }

    fn focused(&self) -> Option<String> {
        unreachable!()
    }

    fn history(&self) -> Vec<Message> {
        unreachable!()
    }

    fn update(&self, _: PoolUpdate) {
        unreachable!()
    }

    fn update_session(&self, _: &str, _: SessionUpdate) {
        unreachable!()
    }

    fn hold_history(&self, _: String) -> BoxFuture<'static, Result<Box<dyn HistoryHold>>> {
        unreachable!()
    }

    fn begin_recovery(&self) -> Box<dyn RecoveryWatch> {
        unreachable!()
    }

    fn resume(
        &self,
        _: String,
        _: String,
        _: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> BoxFuture<'static, Result<bool>> {
        unreachable!()
    }

    fn receive_summary_interaction(&self, _: &str, _: &str, _: SummaryInteraction) {
        unreachable!()
    }

    fn take_summary_context(&self, _: &str) -> Option<ContextReference> {
        unreachable!()
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        unreachable!()
    }
}

impl SessionLogs for Fake {
    fn read<'a>(&'a self, chat: &'a str) -> BoxFuture<'a, Result<Vec<TimedEvent>>> {
        let journal = lock(&self.0.journals)
            .get(chat)
            .cloned()
            .unwrap_or_default();
        Box::pin(async { Ok(journal) })
    }

    fn list(&self, options: SessionListOptions) -> BoxFuture<'_, Result<Vec<SessionSummary>>> {
        let mut chats = lock(&self.0.chats).clone();
        if let Some(query) = options.query {
            chats.retain(|chat| chat.title.contains(&query));
        }
        Box::pin(async { Ok(chats) })
    }

    fn delete<'a>(&'a self, chat: &'a str) -> BoxFuture<'a, Result<DeletedSession>> {
        lock(&self.0.journals).remove(chat);
        lock(&self.0.chats).retain(|known| known.id != chat);
        let deleted = DeletedSession {
            id: chat.to_owned(),
            trash: String::new(),
        };
        Box::pin(async { Ok(deleted) })
    }

    fn close<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn persist(&self, _: Event) -> BoxFuture<'_, Result<()>> {
        unreachable!()
    }

    fn envelopes<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<EventEnvelope>>> {
        unreachable!()
    }

    fn rename<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: TitleSource,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        unreachable!()
    }

    fn fork<'a>(
        &'a self,
        _: &'a str,
        _: ForkSessionOptions,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        unreachable!()
    }

    fn indexed(&self) -> BoxFuture<'_, Result<()>> {
        unreachable!()
    }
}

impl ModelSelection for Fake {
    fn config(&self, _: Option<&str>) -> Arc<HarnessConfig> {
        Arc::clone(&self.0.config)
    }

    fn choice(&self, _: &str) -> Option<ModelChoice> {
        None
    }

    fn conversation(&self, _: Option<&str>) -> bool {
        false
    }

    fn direct(&self, chat: &str) {
        lock(&self.0.direct).push(chat.to_owned());
    }

    fn parse(&self, _: &str) -> Result<ModelChoice> {
        unreachable!()
    }

    fn select(&self, chat: &str, choice: ModelChoice) -> BoxFuture<'static, Result<ModelSelected>> {
        let selected = ModelSelected {
            provider: choice.provider,
            model: choice.model,
            reasoning: choice.reasoning,
            variant: choice.variant,
            session_id: chat.to_owned(),
        };
        Box::pin(async { Ok(selected) })
    }
}

impl ChatNames for Fake {
    fn rename(&self, chat: &str, title: &str) -> BoxFuture<'static, Result<SessionSummary>> {
        lock(&self.0.renamed).push((chat.to_owned(), title.to_owned()));
        let mut chats = lock(&self.0.chats);
        let known = chats.iter_mut().find(|known| known.id == chat).unwrap();
        known.title = title.to_owned();
        let known = known.clone();
        Box::pin(async { Ok(known) })
    }
}

pub fn signal() -> Abort {
    Abort::new()
}
