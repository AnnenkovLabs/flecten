//! Permissions: what a tool asks for, what the rules say and what the user answered.

use fl_base::json::JsonObject;
use fl_proto::check::{ensure, len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

pub use fl_proto::access_mode::Policy as PermissionPolicy;
pub use fl_proto::hooks::HookPermissionAction as PermissionAction;
pub use fl_proto::session_state::{
    ApprovalArgument, ApprovalChoice, ApprovalResolver, ApprovalRisk as PermissionRisk,
    SessionApproval as PendingApprovalView,
};

use crate::attachment::is_sha256;

/// A saved or configured decision. Every absent field matches anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRule {
    pub action: PermissionAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    /// Destructive operation id (`git-push-force`): the rule decides only that operation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risk: Option<String>,
    /// An exact, canonical request. Never a shell prefix or a wildcard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub policy: PermissionPolicy,
    /// An ask checkpoint requires a fresh human answer for every matching operation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The default of a whole kind of actions: it counts only where no other rule matches. Never
    /// read from a file.
    #[serde(skip_deserializing, skip_serializing_if = "std::ops::Not::not")]
    pub baseline: bool,
}

impl PermissionRule {
    /// A rule for every operation of a kind.
    pub fn new(action: PermissionAction, policy: PermissionPolicy) -> Self {
        Self {
            action,
            tool: None,
            path_prefix: None,
            risk: None,
            request_key: None,
            target: None,
            cwd: None,
            policy,
            checkpoint: None,
            note: None,
            baseline: false,
        }
    }

    /// The same rule as the default of its kind of actions.
    pub fn into_baseline(self) -> Self {
        Self {
            baseline: true,
            ..self
        }
    }
}

str_enum!(
    /// Set by the trusted tool descriptor, never by model arguments.
    ToolSafety { Bounded = "bounded", Unbounded = "unbounded" }
);

/// One operation a tool wants to do.
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionRequest {
    /// An MCP tool whose server calls it read-only. Never a reason to allow it.
    pub says_read_only: bool,
    /// Trusted execution boundary requires a fresh human answer, regardless of saved grants.
    pub human_only: bool,
    pub action: PermissionAction,
    pub tool: String,
    pub target: Option<String>,
    pub path: Option<String>,
    pub cwd: String,
    pub args: Option<JsonObject>,
    pub reason: Option<String>,
    pub risks: Vec<PermissionRisk>,
    pub session_id: Option<String>,
    pub safety: Option<ToolSafety>,
    pub paths: Vec<String>,
    pub actor: Option<String>,
}

impl PermissionRequest {
    /// A request with nothing but what every one has.
    pub fn new(action: PermissionAction, tool: &str, cwd: &str) -> Self {
        Self {
            says_read_only: false,
            human_only: false,
            action,
            tool: tool.into(),
            target: None,
            path: None,
            cwd: cwd.into(),
            args: None,
            reason: None,
            risks: Vec::new(),
            session_id: None,
            safety: None,
            paths: Vec::new(),
            actor: None,
        }
    }
}

/// What the rules say about a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionDecision {
    pub policy: PermissionPolicy,
    pub reason: String,
    pub approval_id: Option<String>,
    /// Only this ask may be passed to an independent approval reviewer.
    pub review: bool,
    pub human_only: bool,
}

/// How an approval ended for the waiting tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalOutcome {
    pub choice: ApprovalChoice,
    pub by: ApprovalResolver,
    /// Words of the user that go with the answer.
    pub feedback: Option<String>,
}

/// A request that waits for the user.
#[derive(Debug, Clone, PartialEq)]
pub struct ApprovalPrompt {
    pub id: String,
    pub request: PermissionRequest,
    pub reason: String,
    pub call_id: Option<String>,
    pub human_only: bool,
}

/// Permission that lasts for the chat. Only canonical scopes and hashes are journaled; command
/// contents and secrets stay out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionGrant {
    /// The session that got it.
    pub owner: String,
    /// SHA-256 of the policy it was given under.
    pub policy: String,
    #[serde(flatten)]
    pub scope: GrantScope,
}

/// What a grant covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum GrantScope {
    /// Everything below a folder outside the project.
    Directory { path: String, cwd: String },
    /// One request, by the SHA-256 of its canonical form.
    Exact { request_key: String },
}

impl Validate for SessionGrant {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.owner, 1, usize::MAX, path, "owner")?;
        ensure(is_sha256(&self.policy), path, "policy", "Invalid string")?;
        match &self.scope {
            GrantScope::Directory { path: folder, cwd } => {
                len(folder, 1, usize::MAX, path, "path")?;
                len(cwd, 1, usize::MAX, path, "cwd")
            }
            GrantScope::Exact { request_key } => {
                ensure(is_sha256(request_key), path, "requestKey", "Invalid string")
            }
        }
    }
}

parsed!(SessionGrant);
