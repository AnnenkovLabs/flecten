//! What the parts of a conversation share, and the one task that changes it.

use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use fl_base::{BoxFuture, Error, Result, task};
use fl_events::{Event, EventKind};
use fl_ports::{RunBudget, SessionHandle, SessionOptions, Subscription};
use fl_proto_services::lines::LinesTaskMode;
use tokio::task::AbortHandle;

use super::roles::{Authority, ConfigureRoles, RoleBuilder, RoleOptions};
use super::send::Waiting;
use crate::acceptance::Acceptance;
use crate::accounting::changes_budget;
use crate::mailbox::{Mailbox, lock};
use crate::outlet::Outlet;
use crate::parts::MarkDelegation;
use crate::question::AskModel;
use crate::twin::TwinDriver;
use crate::worker::attachments::AttachmentRelay;
use crate::worker::notices::Notices;
use crate::worker::recovery::Recovery;
use crate::worker::references::References;
use crate::worker::run::RunState;
use crate::worker::tool::ExecuteWorker;
use crate::worker::watchdog::Watchdog;

/// What only the steps of the conversation change.
pub(crate) struct State {
    /// The options of the chat, from which those of the roles are made.
    pub base: SessionOptions,
    pub roles: Arc<RoleOptions>,
    pub acceptance: Acceptance,
    pub recovery: Recovery,
    pub references: References,
    pub relay: AttachmentRelay,
    pub notices: Notices,
    pub run: RunState,
    /// The last checkpoint that a tool of the Worker made.
    pub checkpoint: Option<String>,
    pub rolling_back: bool,
    /// How the message that a line sent wants the work done.
    pub delegated: Option<LinesTaskMode>,
    /// The rights of the current task. New directions end them.
    pub authority: Authority,
    /// The user stopped the chat, so the Worker wakes nobody.
    pub muted: bool,
    pub disposed: bool,
    /// The options of the roles are being made; true when they have to be made once more.
    pub configuring: Option<bool>,
    /// Commands that wait for the options.
    pub waiting: Vec<Waiting>,
    /// The Talker knows of something wrong with the Worker.
    pub alerted: bool,
}

pub(crate) struct Core {
    pub parent_id: String,
    pub worker_id: String,
    pub mail: Mailbox<Core>,
    pub talker: Arc<dyn SessionHandle>,
    pub worker: Arc<dyn SessionHandle>,
    pub ledger: Arc<dyn RunBudget>,
    pub outlet: Outlet,
    pub watchdog: Watchdog,
    pub twin: Option<TwinDriver>,
    pub builder: RoleBuilder,
    pub configure: ConfigureRoles,
    pub execute: ExecuteWorker,
    pub ask_model: AskModel,
    pub mark_delegation: MarkDelegation,
    /// Runs that were asked for and are not looked at yet.
    pub arriving: AtomicUsize,
    pub state: Mutex<State>,
    pub listening: Mutex<Vec<Subscription>>,
}

impl Core {
    /// The state, for a moment. No session, listener or Twin may be called meanwhile.
    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    pub fn is_worker_busy(&self) -> bool {
        self.state().run.executing || self.worker.is_busy()
    }

    /// Tells an event of the chat. Only steps do it, which keeps the order.
    pub fn emit(&self, mut event: Event) -> Event {
        if matches!(event.kind, EventKind::WorkerAcceptance { .. }) {
            self.state().recovery.note(&event.kind);
        }
        self.publish(&mut event);
        self.outlet.track(|tracker| tracker.note(&event));
        if let Some(twin) = &self.twin {
            twin.note(&event);
        }
        if changes_budget(&event) {
            let budget = Box::new(self.ledger.view());
            let kind = EventKind::TaskBudget { budget };
            self.publish(&mut Event::new(&self.parent_id, kind));
        }
        event
    }

    fn publish(&self, event: &mut Event) {
        if let EventKind::SessionStarted(started) = &event.kind
            && started.internal != Some(true)
        {
            let mode = (self.mark_delegation)(event);
            self.state().delegated = mode;
        }
        self.outlet.publish(event);
    }

    /// Tells the state of the assignment, if there is one.
    pub fn tell_acceptance(&self) {
        let state = self.state().acceptance.state().cloned();
        if let Some(state) = state {
            let acceptance = Box::new(state);
            self.emit(Event::new(
                &self.parent_id,
                EventKind::WorkerAcceptance { acceptance },
            ));
        }
    }

    /// Shows an error that belongs to no run.
    pub fn report(&self, error: &Error) {
        self.outlet
            .report(&self.parent_id, "conversation_failed", error);
    }

    /// Ends when everything that happened so far is written down.
    pub fn written(self: &Arc<Self>) -> BoxFuture<'static, Result<()>> {
        let core = self.clone();
        Box::pin(async move {
            core.mail.step(|_| ()).await?;
            core.outlet.persistence.flush().await
        })
    }

    /// Does a step after some time, unless the conversation is gone by then.
    pub fn after(
        self: &Arc<Self>,
        delay: Duration,
        step: impl FnOnce(&Arc<Self>) + Send + 'static,
    ) -> AbortHandle {
        let core = Arc::downgrade(self);
        let work = async move {
            tokio::time::sleep(delay).await;
            if let Some(core) = core.upgrade() {
                core.mail.post(step);
            }
        };
        task::spawn("conversation timer", Box::pin(work)).abort_handle()
    }
}
