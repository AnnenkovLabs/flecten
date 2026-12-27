//! A chat of one agent. It keeps the same budget, bar and Twin as a chat with two.

use fl_events::UsagePrice;
use std::sync::{Arc, Mutex};

use fl_base::{BoxFuture, Error, Result, task};
use fl_events::{Command, Event, EventKind, Message};
use fl_ports::{
    CommandReply, EventListener, PersistEvent, RunBudget, SessionHandle, SessionOptions,
    SessionPeek, SessionUpdate, Subscription, Twin,
};
use fl_session::create_session;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::accounting::{chat_limits, conversation_budget};
use crate::mailbox::{Door, Mailbox, lock};
use crate::outlet::{Outlet, progress_probe};
use crate::parts::{ChatParts, MarkDelegation};
use crate::routing::Reply;
use crate::task_progress::{Estimated, TaskTracker, TrackedWork};
use crate::twin::{ReviewOutcome, TwinDriver, TwinHost};

/// Binds the options of the app to the folder of the chat. The error says why something old stays
/// in use.
pub type BindOptions = Arc<
    dyn Fn(SessionOptions) -> BoxFuture<'static, (SessionOptions, Option<Error>)> + Send + Sync,
>;

/// What a chat of one agent is made of beside its options.
pub struct SingleSetup {
    /// The journal of a reopened chat.
    pub events: Vec<Event>,
    pub twin: Option<Arc<dyn Twin>>,
    pub parts: ChatParts,
    /// Set for a chat whose folder is not that of the project.
    pub bind: Option<BindOptions>,
}

struct Core {
    mail: Mailbox<Core>,
    session: Arc<dyn SessionHandle>,
    outlet: Outlet,
    ledger: Arc<dyn RunBudget>,
    twin: Option<TwinDriver>,
    mark_delegation: MarkDelegation,
    ties: Ties,
    bind: Option<BindOptions>,
    state: Mutex<State>,
    listening: Mutex<Option<Subscription>>,
}

struct State {
    /// The options as the app knows them.
    base: SessionOptions,
    /// Set while a change of the options is not in force yet; `true` when another came meanwhile.
    binding: Option<bool>,
    /// Commands for the options to come.
    waiting: Vec<(Command, oneshot::Sender<Result<CommandReply>>)>,
}

/// Ties the options of the session to the chat.
struct Ties {
    door: Door<Core>,
    ledger: Arc<dyn RunBudget>,
    tracker: Arc<Mutex<TaskTracker>>,
}

impl Ties {
    fn apply(&self, options: SessionOptions) -> SessionOptions {
        let (door, ledger) = (self.door.clone(), self.ledger.clone());
        let estimated = Arc::new(move |answer: Estimated| {
            if let Some(core) = door.chat() {
                core.mail
                    .post(move |core| core.outlet.track(|tracker| tracker.estimate(&answer)));
            }
        });
        let door = self.door.clone();
        let written: PersistEvent = Arc::new(move |_| {
            let core = door.chat();
            Box::pin(async move {
                match core {
                    Some(core) => core.written().await,
                    None => Ok(()),
                }
            })
        });
        let door = self.door.clone();
        SessionOptions {
            task_budget: Some(self.ledger.clone()),
            external_budget_exhausted: Some(Arc::new(move || ledger.stop_reason())),
            progress_probe: Some(progress_probe(self.tracker.clone(), estimated)),
            on_event: Some(written),
            reviewed_outside: Some(Arc::new(move || {
                let twin = door.chat().and_then(|core| core.twin.clone());
                Box::pin(async move {
                    match twin {
                        Some(twin) => twin.reviews().await,
                        None => false,
                    }
                })
            })),
            ..options
        }
    }
}

struct Single(Arc<Core>);

/// Makes a chat of one agent.
pub async fn create_single(
    options: SessionOptions,
    setup: SingleSetup,
) -> Result<Arc<dyn SessionHandle>> {
    let ledger = conversation_budget(&options, &setup.events);
    let tracker = TaskTracker::new(
        TrackedWork::Single,
        &setup.events,
        setup.parts.open_model_stream,
    );
    let tracker = Arc::new(Mutex::new(tracker));
    let door = Door::default();
    let ties = Ties {
        door: door.clone(),
        ledger: ledger.clone(),
        tracker: tracker.clone(),
    };
    let bound = match &setup.bind {
        Some(bind) => match bind(options.clone()).await {
            (bound, None) => bound,
            (_, Some(error)) => return Err(error),
        },
        None => options.clone(),
    };
    let session = create_session(ties.apply(bound), &setup.events, setup.parts.session)?;
    let fallback = options.session_id.clone().unwrap_or("default".to_owned());
    let twin = setup.twin.map(|twin| {
        let host = twin_host(&door, twin, fallback, ledger.clone(), &session);
        TwinDriver::new(host, &setup.events)
    });
    let lost = door.clone();
    let lost = Arc::new(move |error| {
        if let Some(core) = lost.chat() {
            core.outlet.report(&core.id(), "log_failed", &error);
        }
    });
    let core = Arc::new_cyclic(|core| Core {
        mail: Mailbox::new(core.clone()),
        outlet: Outlet::new(options.on_event.clone(), lost, tracker),
        session,
        ledger,
        twin,
        mark_delegation: setup.parts.mark_delegation,
        ties,
        bind: setup.bind,
        state: Mutex::new(State {
            base: options,
            binding: None,
            waiting: Vec::new(),
        }),
        listening: Mutex::default(),
    });
    door.open(&core);
    let own = Arc::downgrade(&core);
    let listener: EventListener = Arc::new(move |event| {
        let (own, event) = (own.upgrade(), event.clone());
        if let Some(core) = own {
            core.mail.post(move |core| core.note(event));
        }
    });
    *lock(&core.listening) = Some(core.session.subscribe(listener));
    Ok(Arc::new(Single(core)))
}

/// What Twin may do in this chat.
fn twin_host(
    door: &Door<Core>,
    twin: Arc<dyn Twin>,
    fallback: String,
    ledger: Arc<dyn RunBudget>,
    session: &Arc<dyn SessionHandle>,
) -> TwinHost {
    let (emits, ends) = (door.clone(), door.clone());
    let (named, chat) = (Arc::downgrade(session), Arc::downgrade(session));
    TwinHost {
        twin: Some(twin),
        session_id: Arc::new(move || {
            let id = named.upgrade().and_then(|session| session.session_id());
            id.unwrap_or_else(|| fallback.clone())
        }),
        ledger,
        emit: Arc::new(move |event| {
            if let Some(core) = emits.chat() {
                core.mail.post(move |core| core.outlet.publish(&event));
            }
        }),
        send_to_chat: Arc::new(move |command| match chat.upgrade() {
            Some(session) => {
                let reply = session.send(command);
                Box::pin(async move { reply.await.map(drop) })
            }
            None => Box::pin(async { Err(Error::invalid("The chat is closed")) }),
        }),
        send_to_worker: None,
        is_worker_running: None,
        on_main_final: Some(Arc::new(move |result, outcome| {
            if let Some(core) = ends.chat() {
                core.mail.post(move |core| {
                    core.outlet
                        .track(|tracker| tracker.reviewed(&result, outcome));
                });
            }
        })),
    }
}

impl Core {
    fn id(&self) -> String {
        let id = self.session.session_id();
        id.or_else(|| lock(&self.state).base.session_id.clone())
            .unwrap_or_default()
    }

    fn note(&self, mut event: Event) {
        (self.mark_delegation)(&mut event);
        self.outlet.publish(&event);
        self.outlet.track(|tracker| tracker.note(&event));
        match (&self.twin, &event.kind) {
            (Some(twin), _) => twin.note(&event),
            (None, EventKind::SessionFinished { result }) => {
                self.outlet
                    .track(|tracker| tracker.reviewed(result, ReviewOutcome::Skip));
            }
            _ => {}
        }
    }

    /// Ends when everything that happened so far is written down.
    async fn written(self: Arc<Self>) -> Result<()> {
        self.mail.step(|_| ()).await?;
        self.outlet.persistence.flush().await
    }

    fn put(&self, options: SessionOptions) {
        let options = self.ties.apply(options);
        self.session
            .update(Box::new(move |current| *current = options));
    }

    /// Binds the options again. Commands that depend on them wait meanwhile.
    fn rebind(self: &Arc<Self>, bind: BindOptions) {
        let base = {
            let mut state = lock(&self.state);
            if let Some(again) = &mut state.binding {
                *again = true;
                return;
            }
            state.binding = Some(false);
            state.base.clone()
        };
        let core = self.clone();
        let work = async move {
            let (options, problem) = bind(base).await;
            core.put(options);
            if let Some(error) = problem {
                core.outlet
                    .report(&core.id(), "conversation_failed", &error);
            }
            let waiting = {
                let mut state = lock(&core.state);
                match state.binding.take() {
                    Some(true) => None,
                    _ => Some(std::mem::take(&mut state.waiting)),
                }
            };
            let Some(waiting) = waiting else {
                return core.rebind(bind);
            };
            for (command, answer) in waiting {
                let reply = core.session.send(command);
                let work = async move {
                    let _ = answer.send(reply.await);
                };
                task::spawn("waiting command", Box::pin(work));
            }
        };
        task::spawn("chat options", Box::pin(work));
    }

    /// Hands a command to the session, once the options it depends on are there.
    fn pass(&self, command: Command) -> Reply {
        if matches!(command, Command::Run(_) | Command::QueueAdd(_)) {
            let mut state = lock(&self.state);
            if state.binding.is_some() {
                let (answer, told) = oneshot::channel();
                state.waiting.push((command, answer));
                return Box::pin(async move {
                    told.await
                        .unwrap_or_else(|_| Err(Error::internal("The chat ended.")))
                });
            }
        }
        self.session.send(command)
    }
}

impl Single {
    /// Ends everything beside the session, which `ending` ends.
    fn end<T: Send + 'static>(&self, ending: BoxFuture<'static, T>) -> BoxFuture<'static, T> {
        let core = self.0.clone();
        Box::pin(async move {
            if let Some(twin) = &core.twin {
                twin.dispose();
            }
            let ended = ending.await;
            core.mail
                .post(|core| core.outlet.track(TaskTracker::stop_review));
            // The chat was told of a failed write when it happened.
            let _ = core.written().await;
            ended
        })
    }
}

impl SessionHandle for Single {
    fn send(&self, command: Command) -> BoxFuture<'static, Result<CommandReply>> {
        let core = self.0.clone();
        let is_status = command == Command::Status;
        if let Command::Stop {
            worker_only: false, ..
        } = command
        {
            core.mail
                .post(|core| core.outlet.track(TaskTracker::stop_review));
            if let Some(twin) = &core.twin {
                twin.stop();
            }
        }
        let reply = core.pass(command);
        Box::pin(async move {
            let reply = reply.await?;
            // The answer comes after the events that the command caused.
            core.mail.step(|_| ()).await?;
            if !is_status {
                return Ok(reply);
            }
            let mut status = reply.into_json()?;
            if let Value::Object(status) = &mut status {
                let looks = core.twin.as_ref().is_some_and(TwinDriver::is_busy);
                status.insert("twin".to_owned(), json!({ "running": looks }));
            }
            Ok(CommandReply::Json(status))
        })
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        self.0.outlet.bus.subscribe(listener)
    }

    fn update(&self, change: SessionUpdate) {
        let core = &self.0;
        let base = {
            let mut state = lock(&core.state);
            let before = state.base.budgets;
            change(&mut state.base);
            let budgets = state.base.budgets;
            if budgets != before {
                core.ledger.set_limits(chat_limits(budgets));
            }
            state.base.clone()
        };
        core.outlet
            .persistence
            .write_to(base.on_event.clone(), None);
        match &core.bind {
            Some(bind) => core.rebind(bind.clone()),
            None => core.put(base),
        }
    }

    fn is_busy(&self) -> bool {
        self.0.session.is_busy()
    }

    fn is_running(&self) -> bool {
        self.0.session.is_running()
    }

    fn peek(&self) -> SessionPeek {
        self.0.session.peek()
    }

    fn waits_for(&self, approval_id: &str) -> bool {
        self.0.session.waits_for(approval_id)
    }

    fn session_id(&self) -> Option<String> {
        self.0.session.session_id()
    }

    fn history(&self) -> Vec<Message> {
        self.0.session.history()
    }

    fn account_usage(&self, receipt: Event, price: UsagePrice) {
        self.0.session.account_usage(receipt, price);
    }

    fn append_history(&self, messages: Vec<Message>) {
        self.0.session.append_history(messages);
    }

    fn flush(&self) -> BoxFuture<'static, Result<()>> {
        let core = self.0.clone();
        Box::pin(async move {
            core.session.flush().await?;
            core.written().await
        })
    }

    fn settled(&self) -> BoxFuture<'static, ()> {
        self.0.session.settled()
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        self.end(self.0.session.dispose())
    }

    fn release(&self) -> BoxFuture<'static, bool> {
        self.end(self.0.session.release())
    }
}
