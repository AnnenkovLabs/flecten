//! How a request starts to wait, and what ends the wait besides an answer.

use std::sync::Arc;

use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, ApprovalResolver, PermissionPolicy,
};
use fl_events::{Event, EventKind};
use fl_ports::{ApprovalGate, OnDrop, PermissionEngine};
use tokio::sync::oneshot;

use super::view::approval_view;
use super::{ApprovalWaiters, Waiter, denied};

impl ApprovalWaiters {
    /// The rules changed: a new mode or a folder grant can decide a request without a click.
    fn rules_changed(&self, serial: u64) {
        let found = {
            let state = self.state();
            let waiter = state.waiting.iter().find(|waiter| waiter.serial == serial);
            waiter.map(|waiter| {
                (
                    waiter.approval.id.clone(),
                    waiter.approval.expires_at,
                    waiter.request.clone(),
                    waiter.authority.clone(),
                )
            })
        };
        let Some((id, expires_at, request, Some(authority))) = found else {
            return;
        };
        if now_ms() >= expires_at {
            return self.expire(serial, ApprovalResolver::Timeout);
        }
        if !authority.pending().iter().any(|item| item.id == id) {
            return;
        }
        let current = authority.check(&request);
        if current.policy == PermissionPolicy::Ask || current.human_only {
            return;
        }
        authority.cancel(&id);
        self.settle(
            serial,
            ApprovalOutcome {
                choice: if current.policy == PermissionPolicy::Deny {
                    ApprovalChoice::Deny
                } else {
                    ApprovalChoice::AllowOnce
                },
                by: ApprovalResolver::Policy,
                feedback: None,
            },
        );
    }

    fn wait(
        &self,
        session_id: &str,
        prompt: ApprovalPrompt,
        signal: Abort,
        authority: Option<Arc<dyn PermissionEngine>>,
    ) -> oneshot::Receiver<ApprovalOutcome> {
        let (done, outcome) = oneshot::channel();
        let foreign = prompt.request.session_id.as_deref();
        if foreign.is_some_and(|owner| owner != session_id) {
            if let Some(authority) = &authority {
                authority.cancel(&prompt.id);
            }
            let _ = done.send(denied(ApprovalResolver::Policy));
            return outcome;
        }
        let timeout = (self.0.timeout)();
        let approval = approval_view(&prompt, authority.as_deref(), timeout);
        let serial = {
            let mut state = self.state();
            state.next += 1;
            let serial = state.next;
            state.waiting.push(Waiter {
                serial,
                session_id: session_id.to_owned(),
                approval: approval.clone(),
                request: prompt.request,
                authority: authority.clone(),
                signal: signal.clone(),
                done,
                watch: OnDrop::none(),
                rules: None,
            });
            serial
        };
        let waiters = self.clone();
        let rules = authority
            .map(|authority| authority.subscribe(Arc::new(move || waiters.rules_changed(serial))));
        let waiters = self.clone();
        let stopped = signal.cancelled();
        let watch = fl_base::task::spawn(
            "approval",
            Box::pin(async move {
                let by = tokio::select! {
                    biased;
                    _ = stopped => ApprovalResolver::Aborted,
                    () = tokio::time::sleep(timeout) => ApprovalResolver::Timeout,
                };
                waiters.expire(serial, by);
            }),
        );
        let watch = OnDrop::new(Box::new(move || watch.abort()));
        {
            let mut state = self.state();
            if let Some(waiter) = state
                .waiting
                .iter_mut()
                .find(|waiter| waiter.serial == serial)
            {
                waiter.watch = watch;
                waiter.rules = rules;
            }
        }
        (self.0.emit)(Event::new(
            session_id,
            EventKind::ApprovalRequested {
                approval: Box::new(approval),
            },
        ));
        self.ended(serial);
        outcome
    }
}

pub(super) struct Gate {
    pub waiters: ApprovalWaiters,
    pub session_id: String,
}

impl ApprovalGate for Gate {
    fn wait(
        &self,
        prompt: ApprovalPrompt,
        signal: Abort,
        authority: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>> {
        let authority = authority.or_else(|| (self.waiters.0.permissions)());
        let outcome = self
            .waiters
            .wait(&self.session_id, prompt, signal, authority);
        Box::pin(async move { Ok(outcome.await.unwrap_or(denied(ApprovalResolver::Aborted))) })
    }
}
