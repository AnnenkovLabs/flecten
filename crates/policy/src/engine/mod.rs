//! The rules of a session with the grants the user gave.

mod approve;
mod evaluate;
mod grants;
mod key;
mod rules;
mod save;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::approval::{
    ApprovalChoice, PermissionAction, PermissionDecision, PermissionPolicy, PermissionRequest,
    PermissionRule, SessionGrant,
};
use fl_ports::{
    ApprovalDecision, LinesPolicy, OnDrop, PendingApproval, PermissionAuthority, PermissionEngine,
    Subscription,
};

pub use key::{grant_label, permission_policy_key, permission_request_key};

/// Saves the rules of an "always" answer in the settings, all of them or none. It must not save
/// them once the signal has fired.
pub type Remember =
    Arc<dyn Fn(Vec<PermissionRule>, Abort) -> BoxFuture<'static, Result<()>> + Send + Sync>;

type Listener = Arc<dyn Fn() + Send + Sync>;

/// What the rules of an engine are made from.
#[derive(Clone, Default)]
pub struct RuleEngineOptions {
    pub rules: Vec<PermissionRule>,
    /// What happens to a destructive operation no rule names; by default as in the parent, or ask.
    pub destructive: Option<PermissionPolicy>,
    /// Changes with every change of the saved settings, also with one that is taken back.
    pub grant_epoch: Option<String>,
    pub lines: Option<Arc<dyn LinesPolicy>>,
}

/// The rules of a session, or of a subagent when it stands on the engine of its parent. Clones
/// share everything.
#[derive(Clone)]
pub struct RuleEngine(Arc<Inner>);

struct Inner {
    state: Mutex<State>,
    listeners: Mutex<BTreeMap<u64, Listener>>,
    parent: Option<Arc<dyn PermissionEngine>>,
    remember: Option<Remember>,
}

#[derive(Default)]
struct State {
    rules: Arc<Vec<PermissionRule>>,
    destructive: Option<PermissionPolicy>,
    grant_epoch: Option<String>,
    lines: Option<Arc<dyn LinesPolicy>>,
    /// Waiting requests, oldest first.
    pending: Vec<PendingApproval>,
    /// Requests granted for the rest of a session, by session and request key.
    session_grants: HashMap<String, HashSet<String>>,
    /// Folders granted for the rest of a session.
    directory_grants: HashMap<String, Vec<PermissionRule>>,
    /// Grants on their way to the settings, by approval; the number tells two of the same id apart.
    saving: HashMap<String, (u64, Abort)>,
    /// Goes up when the rules are replaced.
    version: u64,
    counter: u64,
}

impl RuleEngine {
    /// `remember` saves what the user allows for good. Without it, and without a parent that has
    /// it, such a rule lasts as long as the engine.
    pub fn new(
        options: RuleEngineOptions,
        parent: Option<Arc<dyn PermissionEngine>>,
        remember: Option<Remember>,
    ) -> Self {
        let state = State {
            rules: Arc::new(options.rules),
            destructive: options.destructive,
            grant_epoch: options.grant_epoch,
            lines: options.lines,
            ..State::default()
        };
        let (state, listeners) = (Mutex::new(state), Mutex::default());
        Self(Arc::new(Inner {
            state,
            listeners,
            parent,
            remember,
        }))
    }

    /// Puts new rules in place for the next action of a running session and takes the grants back.
    /// Settings that say the same as before change nothing.
    pub fn replace_rules(&self, options: RuleEngineOptions) {
        let mut state = self.state();
        state.lines = options.lines;
        let destructive = |policy: Option<PermissionPolicy>| self.destructive_or_default(policy);
        let is_same_epoch = options
            .grant_epoch
            .as_ref()
            .is_some_and(|epoch| !epoch.is_empty())
            && options.grant_epoch == state.grant_epoch;
        if is_same_epoch
            && options.rules == *state.rules
            && destructive(options.destructive) == destructive(state.destructive)
        {
            return;
        }
        for (_, signal) in state.saving.values() {
            signal.abort(policy_changed());
        }
        state.rules = Arc::new(options.rules);
        state.destructive = options.destructive;
        state.grant_epoch = options.grant_epoch;
        state.session_grants.clear();
        state.directory_grants.clear();
        state.version += 1;
        drop(state);
        self.notify();
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn destructive_or_default(&self, policy: Option<PermissionPolicy>) -> PermissionPolicy {
        policy.unwrap_or_else(|| match &self.0.parent {
            Some(parent) => parent.authority().destructive(),
            None => PermissionPolicy::Ask,
        })
    }

    fn listeners(&self) -> MutexGuard<'_, BTreeMap<u64, Listener>> {
        self.0
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn notify(&self) {
        let listeners: Vec<Listener> = self.listeners().values().cloned().collect();
        for listener in listeners {
            listener();
        }
    }
}

fn policy_changed() -> Error {
    Error::invalid("Permission policy changed while saving the grant")
}

impl PermissionEngine for RuleEngine {
    fn check(&self, request: &PermissionRequest) -> PermissionDecision {
        self.evaluate(request).decision
    }

    fn decide(&self, request: &PermissionRequest) -> PermissionDecision {
        self.ask(request)
    }

    fn approve(
        &self,
        id: &str,
        choice: ApprovalChoice,
        feedback: Option<&str>,
    ) -> Option<ApprovalDecision> {
        self.answer(id, choice, feedback)
    }

    fn cancel(&self, id: &str) {
        let mut state = self.state();
        if let Some((_, signal)) = state.saving.get(id) {
            signal.abort(Error::invalid("Permission approval was cancelled"));
        }
        state.pending.retain(|approval| approval.id != id);
    }

    fn pending(&self) -> Vec<PendingApproval> {
        self.state().pending.clone()
    }

    fn subscribe(&self, listener: Listener) -> Subscription {
        let id = {
            let mut state = self.state();
            state.counter += 1;
            state.counter
        };
        self.listeners().insert(id, listener.clone());
        let above = self
            .0
            .parent
            .as_ref()
            .map(|parent| parent.subscribe(listener));
        let inner = Arc::downgrade(&self.0);
        OnDrop::new(Box::new(move || {
            if let Some(inner) = inner.upgrade() {
                Self(inner).listeners().remove(&id);
            }
            drop(above);
        }))
    }

    fn revision(&self) -> String {
        let above = self.0.parent.as_ref().map(|parent| parent.revision());
        format!("{}:{}", self.state().version, above.unwrap_or_default())
    }

    fn is_unconditionally_denied(&self, action: PermissionAction, tool: &str, cwd: &str) -> bool {
        self.denies_all(action, tool, cwd)
    }

    fn external_roots(&self, session_id: Option<&str>, cwd: &str) -> Vec<String> {
        self.open_roots(session_id, cwd)
    }

    fn external_denied_roots(&self, cwd: &str) -> Vec<String> {
        self.denied_roots(cwd)
    }

    fn lines_policy(&self, session_id: Option<&str>) -> Option<Arc<dyn LinesPolicy>> {
        let own = self.state().lines.clone();
        match own.filter(|lines| lines.owns(session_id)) {
            Some(lines) => Some(lines),
            None => self.0.parent.as_ref()?.lines_policy(session_id),
        }
    }

    fn session_grant(&self, request: &PermissionRequest) -> Option<SessionGrant> {
        self.grant_for_journal(request)
    }

    fn restore_session_grant(&self, grant: &SessionGrant, owner: &str) -> bool {
        self.restore_grant(grant, owner)
    }

    fn authority(&self) -> &dyn PermissionAuthority {
        self
    }
}

impl PermissionAuthority for RuleEngine {
    fn destructive(&self) -> PermissionPolicy {
        let own = self.state().destructive;
        self.destructive_or_default(own)
    }

    fn full_access(&self) -> bool {
        self.has_full_access()
    }

    fn policy_identity(&self) -> String {
        self.identity()
    }

    fn shared_directory_rules(&self, session_id: &str) -> Vec<PermissionRule> {
        self.directory_rules(session_id)
    }

    fn grant_session(&self, request: &PermissionRequest) {
        self.grant(request);
    }

    fn save_rules(
        &self,
        id: &str,
        rules: Vec<PermissionRule>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<()>> {
        self.save(id, rules, signal)
    }
}
