//! The options of the two sessions: those of the app with the ties to the conversation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use fl_base::BoxFuture;
use fl_base::Result;
use fl_events::queue::SerializedQueue;
use fl_ports::{
    PermissionIntent, PersistEvent, RunBudget, RuntimeText, SessionOptions, SteeringMessage,
    TakeNotices,
};
use fl_store::events::{ReplayEvent, replay_messages};

use super::core::Core;
use crate::mailbox::Door;
use crate::outlet::progress_probe;
use crate::task_progress::{Estimated, TaskTracker};
use crate::worker::tool::ExecuteWorker;
use crate::worker::watchdog::Watchdog;

/// The options of both halves of a chat.
#[derive(Clone)]
pub struct RoleOptions {
    pub talker: SessionOptions,
    pub worker: SessionOptions,
}

/// Makes the options of both halves from those of the chat. The tools of the halves call the second
/// argument.
pub type ConfigureRoles = Arc<
    dyn Fn(SessionOptions, ExecuteWorker) -> BoxFuture<'static, Result<RoleOptions>> + Send + Sync,
>;

/// The right of one execution: the words of a person that its task rests on. Whoever keeps it gets
/// nothing any more once new words came, and never the words of a later task.
#[derive(Clone, Default)]
pub(crate) struct Authority {
    source: Option<PermissionIntent>,
    revoked: Arc<AtomicBool>,
}

impl Authority {
    pub fn new(source: Option<PermissionIntent>) -> Self {
        Self {
            source,
            revoked: Arc::default(),
        }
    }

    pub fn revoke(&self) {
        self.revoked.store(true, Ordering::Release);
    }

    pub fn intent(&self) -> PermissionIntent {
        let own = self.clone();
        Arc::new(move || {
            let source = own
                .source
                .as_ref()
                .filter(|_| !own.revoked.load(Ordering::Acquire));
            source?()
        })
    }
}

/// Ties role options to one conversation.
pub(crate) struct RoleBuilder {
    pub door: Door<Core>,
    pub parent_id: String,
    pub worker_id: String,
    pub ledger: Arc<dyn RunBudget>,
    /// What the Worker did in earlier sessions of the program.
    pub journal: Arc<Vec<ReplayEvent>>,
    /// Queue of the Worker from the disk.
    pub queue: Option<SerializedQueue>,
    pub watchdog: Watchdog,
    pub tracker: Arc<Mutex<TaskTracker>>,
}

impl RoleBuilder {
    pub fn talker(&self, role: &SessionOptions) -> SessionOptions {
        let door = self.door.clone();
        let guard: RuntimeText = Arc::new(move || {
            let core = door.chat()?;
            let active = core.is_worker_busy();
            core.state().acceptance.talker_guard(active)
        });
        let door = self.door.clone();
        let notices: TakeNotices = Arc::new(move || {
            let core = door.chat();
            Box::pin(async move {
                let Some(core) = core else {
                    return Vec::new();
                };
                let text = core.mail.step(|core| core.state().notices.take()).await;
                let message = |text| SteeringMessage {
                    text,
                    notice: true,
                    ..SteeringMessage::default()
                };
                text.ok().flatten().map(message).into_iter().collect()
            })
        });
        SessionOptions {
            session_id: Some(self.parent_id.clone()),
            completion_guard: Some(guard),
            take_notices: Some(notices),
            ..self.shared(role)
        }
    }

    pub fn worker(&self, role: &SessionOptions, authority: &Authority) -> SessionOptions {
        let door = self.door.clone();
        let guard: RuntimeText = Arc::new(move || door.chat()?.state().acceptance.worker_guard());
        let door = self.door.clone();
        let estimated = Arc::new(move |answer: Estimated| {
            if let Some(core) = door.chat() {
                core.mail
                    .post(move |core| core.outlet.track(|tracker| tracker.estimate(&answer)));
            }
        });
        let (clock, twin) = (self.door.clone(), self.door.clone());
        let (stuck, watch) = (self.watchdog.clone(), self.watchdog.clone());
        let (journal, parent_id) = (self.journal.clone(), self.parent_id.clone());
        SessionOptions {
            session_id: Some(self.worker_id.clone()),
            approval_session_id: Some(self.parent_id.clone()),
            completion_guard: Some(guard),
            permission_intent: Some(authority.intent()),
            pages: role.pages.clone().map(|pages| {
                let shown: fl_ports::PageSinkSource =
                    Arc::new(move |id, _| pages(id, Some(&parent_id)));
                shown
            }),
            queue: self.queue.clone(),
            load_history: Some(Arc::new(move |_| {
                let journal = journal.clone();
                Box::pin(async move { Ok(replay_messages(journal.to_vec()).messages) })
            })),
            progress_probe: Some(progress_probe(self.tracker.clone(), estimated)),
            clock: Some(Arc::new(move || clock.chat()?.state().run.clock.clone())),
            reviewed_outside: Some(Arc::new(move || {
                let twin = twin.chat().and_then(|core| core.twin.clone());
                Box::pin(async move {
                    match twin {
                        Some(twin) => twin.reviews().await,
                        None => false,
                    }
                })
            })),
            on_worker_stuck: Some(Arc::new(move |cause| stuck.stuck(cause))),
            watch_terminal: Some(Arc::new(move |session, close| watch.watch(session, close))),
            ..self.shared(role)
        }
    }

    fn shared(&self, role: &SessionOptions) -> SessionOptions {
        let (door, ledger) = (self.door.clone(), self.ledger.clone());
        let written: PersistEvent = Arc::new(move |_| {
            let core = door.chat();
            Box::pin(async move {
                match core {
                    Some(core) => core.written().await,
                    None => Ok(()),
                }
            })
        });
        SessionOptions {
            task_budget: Some(self.ledger.clone()),
            external_budget_exhausted: Some(Arc::new(move || ledger.stop_reason())),
            on_event: Some(written),
            ..role.clone()
        }
    }
}
