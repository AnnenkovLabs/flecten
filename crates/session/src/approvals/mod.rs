//! Tool calls that wait for a permission of the user.

mod gate;
pub(crate) mod record;
mod view;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalResolver, PermissionPolicy, PermissionRequest,
};
use fl_events::{Event, EventKind};
use fl_ports::{ApprovalDecision, ApprovalGate, OnDrop, PermissionEngine, Subscription};
use fl_proto::session_state::{ApprovalResolution, SessionApproval};
use tokio::sync::oneshot;

use crate::Emit;
use crate::questions::KEPT_RESOLUTIONS;

/// The rules of the session now.
pub type CurrentPermissions = Arc<dyn Fn() -> Option<Arc<dyn PermissionEngine>> + Send + Sync>;

/// How long a request waits when the options do not say.
pub const DEFAULT_APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

/// Holds every request until the user, a change of the rules, a timeout or a stop decides it, so
/// that "allow once" lets exactly that call run.
#[derive(Clone)]
pub struct ApprovalWaiters(Arc<Inner>);

struct Inner {
    emit: Emit,
    permissions: CurrentPermissions,
    timeout: Arc<dyn Fn() -> Duration + Send + Sync>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Names each waiter, as an id can come twice.
    next: u64,
    waiting: Vec<Waiter>,
    resolved: Vec<ApprovalResolution>,
}

struct Waiter {
    serial: u64,
    session_id: String,
    approval: SessionApproval,
    request: PermissionRequest,
    authority: Option<Arc<dyn PermissionEngine>>,
    signal: Abort,
    done: oneshot::Sender<ApprovalOutcome>,
    watch: OnDrop,
    rules: Option<Subscription>,
}

fn denied(by: ApprovalResolver) -> ApprovalOutcome {
    ApprovalOutcome {
        choice: ApprovalChoice::Deny,
        by,
        feedback: None,
    }
}

impl ApprovalWaiters {
    /// `emit` gets `approval.requested` and `approval.resolved`; `permissions` decides for a
    /// request that names no engine of its own.
    pub fn new(
        emit: Emit,
        permissions: CurrentPermissions,
        timeout: Arc<dyn Fn() -> Duration + Send + Sync>,
    ) -> Self {
        Self(Arc::new(Inner {
            emit,
            permissions,
            timeout,
            state: Mutex::default(),
        }))
    }

    /// The gate through which the tools of a session ask.
    pub fn gate(&self, session_id: &str) -> Arc<dyn ApprovalGate> {
        Arc::new(gate::Gate {
            waiters: self.clone(),
            session_id: session_id.to_owned(),
        })
    }

    /// Applies an answer. `None` when the request no longer waits; an error when its rule could not
    /// be saved, which denies the call.
    pub fn respond(
        &self,
        id: &str,
        choice: ApprovalChoice,
        feedback: Option<String>,
    ) -> BoxFuture<'static, Result<Option<ApprovalDecision>>> {
        let Some((serial, authority, expires_at)) = self.find(id, |waiter| {
            let authority = waiter.authority.clone();
            (waiter.serial, authority, waiter.approval.expires_at)
        }) else {
            return Box::pin(async { Ok(None) });
        };
        if now_ms() >= expires_at {
            self.expire(serial, ApprovalResolver::Timeout);
            return Box::pin(async { Ok(None) });
        }
        // The answer counts from now on; only saving its rule takes time.
        let decision = authority
            .as_ref()
            .and_then(|authority| authority.approve(id, choice, feedback.as_deref()));
        let (Some(authority), Some(mut decision)) = (authority, decision) else {
            return Box::pin(async { Ok(None) });
        };
        let waiters = self.clone();
        let answer = async move {
            if let Some(persistence) = decision.persistence.take()
                && let Err(error) = persistence.await
            {
                // A timeout or a stop may have decided while the rule was being written.
                return if waiters.settle(serial, denied(ApprovalResolver::Persistence)) {
                    Err(Error::new(
                        error.code,
                        format!(
                            "Permission was not saved; the call was denied. {}",
                            error.message
                        ),
                    )
                    .with_source(error))
                } else {
                    Ok(None)
                };
            }
            if waiters.ended(serial) {
                return Ok(None);
            }
            let refused = choice != ApprovalChoice::Deny
                && authority.check(&decision.request).policy == PermissionPolicy::Deny;
            let outcome = if refused {
                denied(ApprovalResolver::Policy)
            } else {
                ApprovalOutcome {
                    choice: decision.choice,
                    by: ApprovalResolver::User,
                    feedback,
                }
            };
            decision.choice = outcome.choice;
            Ok(waiters.settle(serial, outcome).then_some(decision))
        };
        Box::pin(answer)
    }

    /// Requests that wait, oldest first.
    pub fn pending(&self) -> Vec<SessionApproval> {
        let state = self.state();
        state
            .waiting
            .iter()
            .map(|waiter| waiter.approval.clone())
            .collect()
    }

    /// The last answered requests.
    pub fn resolutions(&self) -> Vec<ApprovalResolution> {
        self.state().resolved.clone()
    }

    /// Denies every waiting request.
    pub fn dispose(&self) {
        let serials: Vec<u64> = {
            let state = self.state();
            state.waiting.iter().map(|waiter| waiter.serial).collect()
        };
        for serial in serials {
            self.expire(serial, ApprovalResolver::Aborted);
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn find<T>(&self, id: &str, read: impl Fn(&Waiter) -> T) -> Option<T> {
        let state = self.state();
        let waiter = state.waiting.iter().find(|waiter| waiter.approval.id == id);
        waiter.map(read)
    }

    /// Whether the request is decided. A stop and a deadline count even before their task ran.
    fn ended(&self, serial: u64) -> bool {
        let by = {
            let state = self.state();
            let Some(waiter) = state.waiting.iter().find(|waiter| waiter.serial == serial) else {
                return true;
            };
            if waiter.signal.is_aborted() {
                ApprovalResolver::Aborted
            } else if now_ms() >= waiter.approval.expires_at {
                ApprovalResolver::Timeout
            } else {
                return false;
            }
        };
        self.expire(serial, by);
        true
    }

    fn expire(&self, serial: u64, by: ApprovalResolver) {
        let Some(waiter) = self.take(serial) else {
            return;
        };
        if let Some(authority) = &waiter.authority {
            authority.cancel(&waiter.approval.id);
        }
        self.finish(waiter, denied(by));
    }

    fn settle(&self, serial: u64, outcome: ApprovalOutcome) -> bool {
        let waiter = self.take(serial);
        let waits = waiter.is_some();
        if let Some(waiter) = waiter {
            self.finish(waiter, outcome);
        }
        waits
    }

    fn take(&self, serial: u64) -> Option<Waiter> {
        let mut state = self.state();
        let at = state
            .waiting
            .iter()
            .position(|waiter| waiter.serial == serial)?;
        Some(state.waiting.remove(at))
    }

    fn finish(&self, waiter: Waiter, outcome: ApprovalOutcome) {
        drop(waiter.rules);
        drop(waiter.watch);
        let ApprovalOutcome { choice, by, .. } = outcome;
        {
            let mut state = self.state();
            state.resolved.push(ApprovalResolution {
                id: waiter.approval.id.clone(),
                choice,
                by,
            });
            if state.resolved.len() > KEPT_RESOLUTIONS {
                state.resolved.remove(0);
            }
        }
        let by_user = by == ApprovalResolver::User;
        let session_grant = (by_user && choice == ApprovalChoice::AllowSession)
            .then_some(waiter.authority.as_ref())
            .flatten()
            .and_then(|authority| authority.session_grant(&waiter.request))
            .map(Box::new);
        (self.0.emit)(Event::new(
            &waiter.session_id,
            EventKind::ApprovalResolved {
                id: waiter.approval.id,
                choice,
                by,
                feedback: outcome.feedback.clone().filter(|_| by_user),
                session_grant,
            },
        ));
        let _ = waiter.done.send(outcome);
    }
}
