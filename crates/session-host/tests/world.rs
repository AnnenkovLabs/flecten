//! Sessions without a model: a run starts, asks for an approval when it is told to, and ends.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, Weak};

use fl_base::{BoxFuture, Error, Result};
use fl_events::command::{QueueAdd, RunCommand};
use fl_events::{Command, Event, Message, RoutedCommand};
use fl_ports::{
    CommandReply, EventListener, SessionFactory, SessionHandle, SessionPeek, SessionPool,
    SessionUpdate, Subscription,
};
use fl_proto::session_state::ApprovalChoice;
use fl_session_host::{Pool, SessionStorage};
use serde_json::json;
use tokio::sync::Notify;

use crate::support::{answered, ended, event, result, started_with};

pub struct World {
    pub sessions: Mutex<Vec<Arc<FakeSession>>>,
    pub evicted: Mutex<Vec<String>>,
    /// Runs wait for an approval.
    pub asks: AtomicBool,
    pub max_active: AtomicUsize,
    /// Runs fail with this text before they start.
    pub refuses: Mutex<Option<String>>,
    /// Where the runs write their events down.
    pub storage: Option<Arc<SessionStorage>>,
    pub secrets: Vec<String>,
    /// Locked by a test that wants a run to stay in its preparation.
    pub preparing: Arc<tokio::sync::Mutex<()>>,
    /// Locked by a test that wants a handle to stay in the making.
    pub making: Arc<tokio::sync::Mutex<()>>,
}

pub struct FakeSession {
    me: Weak<FakeSession>,
    world: Arc<World>,
    id: Mutex<Option<String>>,
    listeners: Arc<Mutex<BTreeMap<u64, EventListener>>>,
    waiting: Mutex<Vec<String>>,
    answered: Notify,
    running: AtomicBool,
    pub commands: Mutex<Vec<Command>>,
    pub updates: AtomicUsize,
    /// A subagent is at work.
    pub subagent: AtomicBool,
    pub queue: AtomicUsize,
    pub disposed: AtomicBool,
    /// It has an open terminal, which outlives a change of the history.
    pub terminal: AtomicBool,
}

struct Factory(Arc<World>);

impl World {
    pub fn new(storage: Option<Arc<SessionStorage>>, secrets: Vec<String>) -> Arc<Self> {
        Arc::new(Self {
            sessions: Mutex::default(),
            evicted: Mutex::default(),
            asks: AtomicBool::new(false),
            max_active: AtomicUsize::new(4),
            refuses: Mutex::default(),
            storage,
            secrets,
            preparing: Arc::default(),
            making: Arc::default(),
        })
    }

    pub fn pool(self: &Arc<Self>) -> Arc<Pool> {
        Arc::new(Pool::new(Arc::new(Factory(Arc::clone(self))), None))
    }

    pub fn session(&self, id: &str) -> Arc<FakeSession> {
        let sessions = self.sessions.lock().unwrap();
        let found = sessions
            .iter()
            .rfind(|session| session.session_id().as_deref() == Some(id));
        Arc::clone(found.unwrap())
    }

    pub fn made(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }
}

impl SessionFactory for Factory {
    fn create(
        &self,
        session_id: Option<String>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>> {
        let world = Arc::clone(&self.0);
        Box::pin(async move {
            drop(world.making.lock().await);
            let session = Arc::new_cyclic(|me| FakeSession {
                me: me.clone(),
                world: Arc::clone(&world),
                id: Mutex::new(session_id),
                listeners: Arc::default(),
                waiting: Mutex::default(),
                answered: Notify::new(),
                running: AtomicBool::new(false),
                commands: Mutex::default(),
                updates: AtomicUsize::new(0),
                subagent: AtomicBool::new(false),
                queue: AtomicUsize::new(0),
                disposed: AtomicBool::new(false),
                terminal: AtomicBool::new(false),
            });
            world.sessions.lock().unwrap().push(Arc::clone(&session));
            Ok(session as Arc<dyn SessionHandle>)
        })
    }

    fn max_active(&self) -> usize {
        self.0.max_active.load(SeqCst)
    }

    fn before_run(&self, _session_id: Option<String>) -> BoxFuture<'static, Result<()>> {
        let preparing = Arc::clone(&self.0.preparing);
        Box::pin(async move {
            drop(preparing.lock().await);
            Ok(())
        })
    }

    fn on_evict(&self, session_id: String) -> BoxFuture<'static, ()> {
        self.0.evicted.lock().unwrap().push(session_id);
        Box::pin(async {})
    }

    fn secrets(&self) -> Vec<String> {
        self.0.secrets.clone()
    }
}

impl FakeSession {
    pub async fn tell(&self, event: Event) {
        let listeners: Vec<_> = self.listeners.lock().unwrap().values().cloned().collect();
        listeners.iter().for_each(|listener| listener(&event));
        if let Some(storage) = &self.world.storage {
            storage.write(event).await.unwrap();
        }
    }

    async fn run(&self, command: RunCommand) -> Result<CommandReply> {
        if let Some(refusal) = self.world.refuses.lock().unwrap().clone() {
            return Err(Error::invalid(refusal));
        }
        let fresh = || format!("s_{}", self.world.made());
        let id = self
            .id
            .lock()
            .unwrap()
            .clone()
            .or(command.session_id)
            .unwrap_or_else(fresh);
        *self.id.lock().unwrap() = Some(id.clone());
        // Before anyone sees it run: a stop that comes at once must find what it ends.
        let asks = self.world.asks.load(SeqCst);
        if asks {
            self.waiting.lock().unwrap().push(format!("a_{id}"));
        }
        self.running.store(true, SeqCst);
        let mut start = json!({ "prompt": command.prompt });
        if command.resumed {
            start["resumed"] = true.into();
        }
        if let Some(snapshot) = command.attachment_snapshot {
            start["attachmentSnapshot"] = serde_json::to_value(snapshot).unwrap();
        }
        if let Some(share) = command.voice_share {
            start["voiceShare"] = share.into();
        }
        self.tell(started_with(&id, start)).await;
        if asks {
            let approval = format!("a_{id}");
            self.tell(event(json!({
                "type": "approval.requested",
                "sessionId": id,
                "approval": {
                    "id": approval, "action": "shell", "tool": "bash", "target": "test",
                    "reason": "review", "createdAt": 1, "expiresAt": 2,
                },
            })))
            .await;
            while !self.waiting.lock().unwrap().is_empty() {
                self.answered.notified().await;
            }
        }
        self.tell(answered(&id, "answer")).await;
        self.running.store(false, SeqCst);
        let end = if self.disposed.load(SeqCst) {
            "stopped"
        } else {
            "end"
        };
        self.tell(ended(&id, end)).await;
        let result = serde_json::from_value(result(&id, end)).unwrap();
        Ok(CommandReply::Run(Box::new(result)))
    }

    async fn resolve(&self, ids: &[String], choice: ApprovalChoice) -> CommandReply {
        let id = self.session_id().unwrap();
        for approval in ids {
            assert!(
                self.waits_for(approval),
                "{id} does not wait for {approval}"
            );
            self.tell(event(json!({
                "type": "approval.resolved", "sessionId": id, "id": approval,
                "choice": choice, "by": "user",
            })))
            .await;
        }
        self.waiting
            .lock()
            .unwrap()
            .retain(|waiting| !ids.contains(waiting));
        self.answered.notify_one();
        CommandReply::Json(json!(ids))
    }
}

impl SessionHandle for FakeSession {
    fn send(&self, command: Command) -> BoxFuture<'static, Result<CommandReply>> {
        self.commands.lock().unwrap().push(command.clone());
        let me = self.me.upgrade().unwrap();
        Box::pin(async move {
            match command {
                Command::Run(run) => me.run(*run).await,
                Command::ApprovalRespond { id, decision, .. } => {
                    Ok(me.resolve(&[id], decision).await)
                }
                Command::ApprovalAllowAll { ids } => {
                    Ok(me.resolve(&ids, ApprovalChoice::AllowOnce).await)
                }
                Command::ApprovalDenyAll { ids } => {
                    Ok(me.resolve(&ids, ApprovalChoice::Deny).await)
                }
                Command::Stop { .. } => {
                    me.waiting.lock().unwrap().clear();
                    me.answered.notify_one();
                    Ok(CommandReply::Json(json!({ "stopped": true })))
                }
                _ => Ok(CommandReply::Json(json!({ "ok": true }))),
            }
        })
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let key = NEXT.fetch_add(1, SeqCst);
        self.listeners.lock().unwrap().insert(key, listener);
        let listeners = Arc::clone(&self.listeners);
        Subscription::new(Box::new(move || {
            listeners.lock().unwrap().remove(&key);
        }))
    }

    fn update(&self, _change: SessionUpdate) {
        self.updates.fetch_add(1, SeqCst);
    }

    fn is_busy(&self) -> bool {
        self.is_running() || self.subagent.load(SeqCst)
    }

    fn is_running(&self) -> bool {
        self.running.load(SeqCst)
    }

    fn peek(&self) -> SessionPeek {
        SessionPeek {
            running: self.is_running(),
            queue: self.queue.load(SeqCst),
            approvals: self.waiting.lock().unwrap().len(),
            ..SessionPeek::default()
        }
    }

    fn waits_for(&self, approval_id: &str) -> bool {
        self.waiting
            .lock()
            .unwrap()
            .iter()
            .any(|id| id == approval_id)
    }

    fn session_id(&self) -> Option<String> {
        self.id.lock().unwrap().clone()
    }

    fn history(&self) -> Vec<Message> {
        Vec::new()
    }

    fn append_history(&self, _messages: Vec<Message>) {}

    fn flush(&self) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn settled(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        self.disposed.store(true, SeqCst);
        self.waiting.lock().unwrap().clear();
        self.answered.notify_one();
        Box::pin(async {})
    }

    fn release(&self) -> BoxFuture<'static, bool> {
        let (end, kept) = (self.dispose(), self.terminal.load(SeqCst));
        Box::pin(async move {
            end.await;
            kept
        })
    }
}

pub fn to(session_id: Option<&str>, command: Command) -> RoutedCommand {
    RoutedCommand {
        session_id: session_id.map(str::to_owned),
        command,
    }
}

pub fn run(session_id: Option<&str>, prompt: &str) -> RoutedCommand {
    let run = RunCommand {
        prompt: prompt.into(),
        ..RunCommand::default()
    };
    to(session_id, Command::Run(Box::new(run)))
}

pub fn queued(session_id: &str, text: &str) -> RoutedCommand {
    let add = QueueAdd {
        text: text.into(),
        ..QueueAdd::default()
    };
    to(Some(session_id), Command::QueueAdd(Box::new(add)))
}

pub fn stop(session_id: Option<&str>) -> RoutedCommand {
    to(
        session_id,
        Command::Stop {
            mode: None,
            worker_only: false,
        },
    )
}

/// Collects the events of a pool.
pub fn listen(pool: &Pool) -> (Arc<Mutex<Vec<Event>>>, Subscription) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&events);
    let listener = Arc::new(move |event: &Event| heard.lock().unwrap().push(event.clone()));
    let subscription = pool.subscribe(listener);
    (events, subscription)
}
