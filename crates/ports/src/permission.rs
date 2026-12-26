//! Permissions: the rules, the requests that wait for the user, and who answers them.

use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, PermissionAction, PermissionDecision,
    PermissionPolicy, PermissionRequest, PermissionRule, SessionGrant,
};
use fl_proto::question::{PendingQuestion, QuestionPrompt, QuestionResolution};

use crate::Subscription;

/// A request the rules left to the user.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingApproval {
    pub id: String,
    pub created_at: i64,
    pub request: PermissionRequest,
    /// Risk ids that asked; `AllowAlways` remembers a rule for each of them.
    pub asked_risks: Vec<String>,
    /// False when only risks asked and the action itself was already allowed.
    pub asked_action: bool,
    pub reason: Option<String>,
    pub human_only: bool,
}

/// An answered request.
pub struct ApprovalDecision {
    pub id: String,
    pub request: PermissionRequest,
    pub choice: ApprovalChoice,
    pub created_at: i64,
    pub resolved_at: i64,
    /// The rules changed since the question, so the answer no longer allows it.
    pub stale: bool,
    pub feedback: Option<String>,
    /// Saving of the rule of `AllowAlways`; the call runs only after it succeeded.
    pub persistence: Option<BoxFuture<'static, Result<()>>>,
}

/// The rules of a session with the grants the user gave.
pub trait PermissionEngine: Send + Sync {
    /// What the rules say, without a question to the user.
    fn check(&self, request: &PermissionRequest) -> PermissionDecision;

    /// Like `check`; an ask gets an `approval_id` and waits in `pending`.
    fn decide(&self, request: &PermissionRequest) -> PermissionDecision;

    /// Answers a waiting request; `None` when it is gone.
    fn approve(
        &self,
        id: &str,
        choice: ApprovalChoice,
        feedback: Option<&str>,
    ) -> Option<ApprovalDecision>;

    /// Forgets a waiting request without an answer.
    fn cancel(&self, id: &str);

    /// Waiting requests, oldest first.
    fn pending(&self) -> Vec<PendingApproval>;

    /// Told when the rules or the grants change.
    fn subscribe(&self, listener: Arc<dyn Fn() + Send + Sync>) -> Subscription;

    /// Changes with every change of the rules or the grants.
    fn revision(&self) -> String;

    /// Whether a rule denies the whole tool, whatever its arguments are.
    fn is_unconditionally_denied(&self, action: PermissionAction, tool: &str, cwd: &str) -> bool;

    /// Folders outside `cwd` that the session may use.
    fn external_roots(&self, session_id: Option<&str>, cwd: &str) -> Vec<String>;

    /// Folders outside `cwd` that a rule denies.
    fn external_denied_roots(&self, cwd: &str) -> Vec<String>;

    /// The limits of a session that a line of Lines leads.
    fn lines_policy(&self, session_id: Option<&str>) -> Option<Arc<dyn LinesPolicy>>;

    /// The grant `AllowSession` gives for a request, for the journal.
    fn session_grant(&self, request: &PermissionRequest) -> Option<SessionGrant>;

    /// Brings back a grant of the journal; false when the rules changed or it belongs to another
    /// session.
    fn restore_session_grant(&self, grant: &SessionGrant, owner: &str) -> bool;

    /// What a child engine takes from this one.
    fn authority(&self) -> &dyn PermissionAuthority;
}

/// The side of an engine that the engine of a subagent builds on. Only `fl-policy` uses it.
pub trait PermissionAuthority: Send + Sync {
    /// What happens to a destructive action without a rule.
    fn destructive(&self) -> PermissionPolicy;

    /// Whether the user gave full access.
    fn full_access(&self) -> bool;

    /// Names the configured rules, so that a saved grant is refused after they change.
    fn policy_identity(&self) -> String;

    /// Folders outside the workspace that the parent may use, as rules.
    fn shared_directory_rules(&self, session_id: &str) -> Vec<PermissionRule>;

    /// Grants a request for the rest of the session.
    fn grant_session(&self, request: &PermissionRequest);

    /// Saves the rules of an `AllowAlways` in the settings; fails when `signal` fires or the policy
    /// changes meanwhile.
    fn save_rules(
        &self,
        id: &str,
        rules: Vec<PermissionRule>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<()>>;
}

/// What sessions that a line leads may not do, whatever the rules say.
pub trait LinesPolicy: Send + Sync {
    /// Whether the session belongs to a line.
    fn owns(&self, session_id: Option<&str>) -> bool;

    /// Extra rules for these sessions only.
    fn rules(&self) -> Vec<PermissionRule>;

    /// Paths nobody reads or writes.
    fn closed(&self) -> Vec<String>;

    fn read_only(&self) -> Vec<String>;

    fn writable(&self) -> Vec<String>;

    /// Roots of the projects the line can know of, read fresh and bounded.
    fn projects(&self) -> Vec<String>;

    /// A deny for a path that is off limits for a line. Nothing opens it, not even full access.
    fn refuse(&self, request: &PermissionRequest, path: &Path) -> Option<PermissionDecision>;
}

/// Waits for the answer of the user to a request.
pub trait ApprovalGate: Send + Sync {
    /// Shows the request and waits. `authority` is the engine that asked when it is not the one of
    /// the session, as for a subagent. A timeout or an abort is an outcome, not an error.
    fn wait(
        &self,
        prompt: ApprovalPrompt,
        signal: Abort,
        authority: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>>;
}

/// Puts questions of the model to the user.
pub trait QuestionGate: Send + Sync {
    /// Asks and waits for the answer.
    fn ask(
        &self,
        prompt: QuestionPrompt,
        signal: Abort,
    ) -> BoxFuture<'static, Result<QuestionResolution>>;

    /// Asks and lets the run go on; the answer comes as a message. `None` where that is impossible.
    fn ask_background(&self, prompt: QuestionPrompt) -> Option<PendingQuestion>;
}
