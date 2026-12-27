//! The conversation as one session.

use fl_events::{Event, EventKind, UsagePrice};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use fl_base::{BoxFuture, Result, task};
use fl_events::{Command, Message};
use fl_ports::{
    CommandReply, EventListener, SessionHandle, SessionPeek, SessionUpdate, Subscription,
};

use super::core::Core;
use super::execution::stop;
use super::roles::RoleOptions;
use crate::accounting::chat_limits;
use crate::routing;

/// The handle that clients and the app hold.
pub(crate) struct Conversation(pub Arc<Core>);

impl Core {
    /// Makes the options of both roles again. Commands that depend on them wait meanwhile.
    fn reconfigure(self: &Arc<Self>) {
        let base = {
            let mut state = self.state();
            if let Some(again) = &mut state.configuring {
                *again = true;
                return;
            }
            state.configuring = Some(false);
            state.base.clone()
        };
        let roles = (self.configure)(base, self.execute.clone());
        let core = self.clone();
        let work = async move {
            let roles = roles.await;
            core.mail.post(move |core| core.configured(roles));
        };
        task::spawn("conversation options", Box::pin(work));
    }

    fn configured(self: &Arc<Self>, roles: Result<RoleOptions>) {
        match roles {
            Ok(roles) => {
                let authority = self.state().authority.clone();
                let talker = self.builder.talker(&roles.talker);
                let worker = self.builder.worker(&roles.worker, &authority);
                self.state().roles = Arc::new(roles);
                self.talker
                    .update(Box::new(move |options| *options = talker));
                self.worker
                    .update(Box::new(move |options| *options = worker));
            }
            Err(error) => self.report(&error),
        }
        let again = self.state().configuring.take();
        if again == Some(true) {
            return self.reconfigure();
        }
        let waiting = std::mem::take(&mut self.state().waiting);
        for command in waiting {
            self.take(command);
        }
    }

    async fn dispose(self: Arc<Self>, hands_over: bool) -> bool {
        let stopping = self.mail.step(|core| {
            core.state().disposed = true;
            if let Some(twin) = &core.twin {
                twin.dispose();
            }
            core.end_run();
            let settled = core.state().run.settled.clone();
            let stopped = (core.talker.send(stop(None)), core.worker.send(stop(None)));
            (stopped, settled)
        });
        if let Ok(((talker, worker), settled)) = stopping.await {
            let _ = tokio::join!(talker, worker);
            if let Some(settled) = settled {
                settled.await;
            }
        }
        let kept = if hands_over {
            let (talker, worker) = tokio::join!(self.talker.release(), self.worker.release());
            talker || worker
        } else {
            tokio::join!(self.talker.dispose(), self.worker.dispose());
            false
        };
        // Nobody can act on a failed write any more; the chat was told of it when it happened.
        let _ = self.written().await;
        kept
    }
}

impl SessionHandle for Conversation {
    fn send(&self, command: Command) -> BoxFuture<'static, Result<CommandReply>> {
        self.0.send(command)
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        self.0.outlet.bus.subscribe(listener)
    }

    fn update(&self, change: SessionUpdate) {
        self.0.mail.post(move |core| {
            let (budgets, on_event) = {
                let mut state = core.state();
                let before = state.base.budgets;
                change(&mut state.base);
                let budgets = state.base.budgets;
                let changed = (budgets != before).then_some(budgets);
                (changed, state.base.on_event.clone())
            };
            core.outlet.persistence.write_to(on_event, None);
            if let Some(budgets) = budgets {
                core.ledger.set_limits(chat_limits(budgets));
            }
            core.reconfigure();
        });
    }

    fn is_busy(&self) -> bool {
        let core = &self.0;
        self.is_running() || core.talker.peek().jobs + core.worker.peek().jobs > 0
    }

    fn is_running(&self) -> bool {
        let core = &self.0;
        let own = {
            let state = core.state();
            state.run.executing || state.rolling_back || state.notices.is_waking()
        };
        own || core.arriving.load(Ordering::Acquire) > 0
            || core.talker.is_busy()
            || core.worker.is_busy()
    }

    fn peek(&self) -> SessionPeek {
        routing::peek(&self.0.talker, &self.0.worker)
    }

    fn waits_for(&self, approval_id: &str) -> bool {
        self.0.talker.waits_for(approval_id) || self.0.worker.waits_for(approval_id)
    }

    fn session_id(&self) -> Option<String> {
        Some(self.0.parent_id.clone())
    }

    fn history(&self) -> Vec<Message> {
        self.0.talker.history()
    }

    fn account_usage(&self, receipt: Event, price: UsagePrice) {
        self.0.mail.post(move |core| {
            let view = match &receipt.kind {
                EventKind::Usage { usage, .. } => core.ledger.add(usage, Some(&price)),
                _ => core.ledger.unavailable(),
            };
            core.emit(receipt);
            let budget = Box::new(view);
            core.emit(Event::new(
                &core.parent_id,
                EventKind::TaskBudget { budget },
            ));
        });
    }

    fn append_history(&self, messages: Vec<Message>) {
        self.0.talker.append_history(messages);
    }

    fn flush(&self) -> BoxFuture<'static, Result<()>> {
        let core = self.0.clone();
        Box::pin(async move {
            tokio::try_join!(core.talker.flush(), core.worker.flush())?;
            core.written().await
        })
    }

    fn settled(&self) -> BoxFuture<'static, ()> {
        self.0.talker.settled()
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        let core = self.0.clone();
        Box::pin(async move {
            core.dispose(false).await;
        })
    }

    fn release(&self) -> BoxFuture<'static, bool> {
        Box::pin(self.0.clone().dispose(true))
    }
}
