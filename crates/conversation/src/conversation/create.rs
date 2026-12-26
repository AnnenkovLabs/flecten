//! Puts a conversation together from its journal and the options of its halves.

use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::hash::new_id;
use fl_base::{BoxFuture, Error, Result};
use fl_events::command::QueueAdd;
use fl_events::{Command, Event, EventKind};
use fl_ports::{EventListener, SessionHandle, SessionOptions, Twin};
use fl_session::create_session;
use fl_store::events::ReplayEvent;
use fl_store::queue::restored_queue;

use super::core::{Core, State};
use super::handle::Conversation;
use super::roles::{Authority, ConfigureRoles, RoleBuilder};
use crate::acceptance::Acceptance;
use crate::accounting::conversation_budget;
use crate::mailbox::{Door, Mailbox, lock};
use crate::outlet::Outlet;
use crate::parts::ChatParts;
use crate::task_progress::{TaskTracker, TrackedWork};
use crate::twin::{TwinDriver, TwinHost};
use crate::worker::attachments::AttachmentRelay;
use crate::worker::notices::{Notice, Notices};
use crate::worker::recovery::Recovery;
use crate::worker::references::References;
use crate::worker::run::{RunState, restored_result};
use crate::worker::tool::ExecuteWorker;
use crate::worker::watchdog::Watchdog;

const INTERRUPTED: &str = "Worker execution was interrupted. Inspect actual files and process state before resuming; previous completion is unconfirmed.";

/// What a chat with a Talker and a Worker is made of beside its options.
pub struct ConversationSetup {
    /// The journal of a reopened chat.
    pub events: Vec<Event>,
    pub twin: Option<Arc<dyn Twin>>,
    pub configure: ConfigureRoles,
    pub parts: ChatParts,
    /// Least time between two updates of the Talker about work in progress; 150 seconds when `None`.
    pub progress_interval: Option<Duration>,
    /// How long a terminal of the Worker may be silent; 30 seconds when `None`.
    pub terminal_silence: Option<Duration>,
}

/// Makes two sessions that can be stopped apart, behind the handle of one.
pub async fn create_conversation(
    mut options: SessionOptions,
    setup: ConversationSetup,
) -> Result<Arc<dyn SessionHandle>> {
    let parent_id = options.session_id.clone().unwrap_or_else(|| new_id("s"));
    let worker_id = format!("{parent_id}_worker");
    let ledger = conversation_budget(&options, &setup.events);
    options.session_id = Some(parent_id.clone());
    options.task_budget = Some(ledger.clone());

    let door = Door::default();
    let execute = execute(&door);
    let roles = (setup.configure)(options.clone(), execute.clone()).await?;
    if let Some(modules) = &options.modules {
        modules.share_session(&parent_id, &worker_id).await?;
    }
    let alarm = door.clone();
    let watchdog = Watchdog::new(
        Arc::new(move |message| {
            if let Some(core) = alarm.chat() {
                core.mail.post(move |core| core.alert(message));
            }
        }),
        setup.terminal_silence,
    );
    let tracker = TaskTracker::new(
        TrackedWork::Worker,
        &setup.events,
        setup.parts.open_model_stream,
    );
    let tracker = Arc::new(Mutex::new(tracker));
    let builder = RoleBuilder {
        door: door.clone(),
        parent_id: parent_id.clone(),
        worker_id: worker_id.clone(),
        ledger: ledger.clone(),
        journal: Arc::new(journal_of_worker(&setup.events)),
        queue: restored_queue(&options.cwd, &worker_id).await?,
        watchdog: watchdog.clone(),
        tracker: tracker.clone(),
    };
    let authority = Authority::default();
    let journal = builder.journal.iter().map(|entry| entry.event.clone());
    let journal: Vec<Event> = journal.collect();
    let session = setup.parts.session;
    let worker = create_session(
        builder.worker(&roles.worker, &authority),
        &journal,
        session.clone(),
    )?;
    let talker = create_session(builder.talker(&roles.talker), &[], session)?;

    let acceptance = Acceptance::restore(&setup.events);
    let (result, interrupted) = restored_result(&setup.events, !acceptance.is_unfinished());
    let mut notices = Notices::new(&worker_id, setup.progress_interval);
    if interrupted {
        notices.put(Notice::Interrupted, INTERRUPTED.to_owned());
    }
    let twin = setup.twin.map(|twin| {
        let host = twin_host(&door, twin, &parent_id, ledger.clone());
        TwinDriver::new(host, &setup.events)
    });
    let lost = door.clone();
    let lost = Arc::new(move |error| {
        if let Some(core) = lost.chat() {
            core.report(&error);
        }
    });
    let outlet = Outlet::new(options.on_event.clone(), lost, tracker);
    let state = State {
        relay: AttachmentRelay::restore(&options.cwd, &parent_id, &setup.events),
        recovery: Recovery::restore(&setup.events),
        run: RunState::restore(&setup.events, result),
        base: options,
        roles: Arc::new(roles),
        acceptance,
        references: References::default(),
        notices,
        checkpoint: None,
        rolling_back: false,
        delegated: None,
        authority,
        muted: false,
        disposed: false,
        configuring: None,
        waiting: Vec::new(),
        alerted: false,
    };
    let core = Arc::new_cyclic(|core| Core {
        parent_id,
        worker_id,
        mail: Mailbox::new(core.clone()),
        talker,
        worker,
        ledger,
        outlet,
        watchdog,
        twin,
        builder,
        configure: setup.configure,
        execute,
        ask_model: setup.parts.ask_model,
        mark_delegation: setup.parts.mark_delegation,
        arriving: AtomicUsize::new(0),
        state: Mutex::new(state),
        listening: Mutex::default(),
    });
    door.open(&core);
    listen(&core);
    Ok(Arc::new(Conversation(core)))
}

fn journal_of_worker(events: &[Event]) -> Vec<ReplayEvent> {
    let numbered = events.iter().zip(1..);
    let own = numbered.filter_map(|(event, seq)| match &event.kind {
        EventKind::WorkerEvent { event } => Some(ReplayEvent {
            seq,
            event: (**event).clone(),
        }),
        _ => None,
    });
    own.collect()
}

/// Carries out the requests of the role tools. What was asked is done to its end, also when the call
/// is given up.
fn execute(door: &Door<Core>) -> ExecuteWorker {
    let door = door.clone();
    Arc::new(move |request, context| match door.chat() {
        Some(core) => {
            let work = core.control(request, context);
            fl_base::task::detached("worker request", Box::pin(work))
        }
        None => Box::pin(async { Err(Error::invalid("Conversation is closed")) }),
    })
}

fn listen(core: &Arc<Core>) {
    let own = Arc::downgrade(core);
    let worker: EventListener = Arc::new(move |event| {
        let (own, event) = (own.upgrade(), event.clone());
        if let Some(core) = own {
            core.mail.post(move |core| core.note_worker(&event));
        }
    });
    let own = Arc::downgrade(core);
    let talker: EventListener = Arc::new(move |event| {
        let (own, event) = (own.upgrade(), event.clone());
        if let Some(core) = own {
            core.mail.post(move |core| core.note_talker(event));
        }
    });
    *lock(&core.listening) = vec![core.worker.subscribe(worker), core.talker.subscribe(talker)];
}

/// What Twin may do in this chat.
fn twin_host(
    door: &Door<Core>,
    twin: Arc<dyn Twin>,
    parent_id: &str,
    ledger: Arc<dyn fl_ports::RunBudget>,
) -> TwinHost {
    let id = parent_id.to_owned();
    let (emits, chats, steers, runs) = (door.clone(), door.clone(), door.clone(), door.clone());
    let gone = || -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Err(Error::invalid("Conversation is closed")) })
    };
    TwinHost {
        twin: Some(twin),
        session_id: Arc::new(move || id.clone()),
        ledger,
        emit: Arc::new(move |event| {
            if let Some(core) = emits.chat() {
                core.mail.post(move |core| {
                    core.emit(event);
                });
            }
        }),
        send_to_chat: Arc::new(move |command| {
            let Some(core) = chats.chat() else {
                return gone();
            };
            Box::pin(async move { core.send(command).await.map(drop) })
        }),
        send_to_worker: Some(Arc::new(move |command| {
            let Some(core) = steers.chat() else {
                return gone();
            };
            let sent = core.mail.step(move |core| match command {
                Command::QueueAdd(message) => core.steer_worker(QueueAdd { ..*message }),
                command => core.worker.send(command),
            });
            Box::pin(async move { sent.await?.await.map(drop) })
        })),
        is_worker_running: Some(Arc::new(move || {
            runs.chat().is_some_and(|core| core.is_worker_busy())
        })),
        on_main_final: None,
    }
}
