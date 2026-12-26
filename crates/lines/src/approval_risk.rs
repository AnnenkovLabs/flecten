//! Which approvals a line may give for its own tasks.

use std::sync::Arc;

use serde_json::json;

use crate::project::Project;
use crate::requests::{Approval, Pending};
use crate::task_status::{Status, pending_of};

/// Whether the harm of a destructive rule, by its id, stays inside the workspace.
pub type StaysInside = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// Only the person may answer when the approval is unknown, the permission engine demands a human,
/// the access mode of the project is not `agent` or `full`, or a destructive risk is not undoable:
/// any risk outside a sandbox, and one that reaches beyond the workspace even inside a sandbox.
///
/// What is left is routine: a path outside the project, or a destructive command that stays inside
/// the sandbox. Any other question comes from a rule the person wrote, so it is theirs.
pub fn critical(
    approval: Option<&Approval>,
    sandboxed: bool,
    access_mode: Option<&str>,
    stays_inside: &StaysInside,
) -> bool {
    let Some(approval) = approval.filter(|_| matches!(access_mode, Some("agent" | "full"))) else {
        return true;
    };
    if approval.human_only == Some(true) {
        return true;
    }
    let risks = approval.risks.as_deref().unwrap_or_default();
    if risks.is_empty() {
        return approval.action.as_deref() != Some("external_path");
    }
    risks
        .iter()
        .any(|risk| !sandboxed || !stays_inside(&risk.id))
}

/// The live approval of a task and whether only the person may answer it.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveApproval {
    /// Absent when nothing waits under the id any more.
    pub approval: Option<Approval>,
    pub critical: bool,
}

/// Asks the task itself. Whatever cannot be read is critical.
pub(crate) async fn inspect_approval(
    project: &Project,
    session_id: &str,
    approval_id: &str,
    sandboxed: bool,
    stays_inside: &StaysInside,
) -> LiveApproval {
    let status = project
        .send("status", json!({ "sessionId": session_id }))
        .await
        .and_then(Status::parse)
        .ok();
    let approval = status.as_ref().and_then(|status| {
        pending_of(status)
            .into_iter()
            .find_map(|pending| match pending {
                Pending::Approval { approval } if approval.id == approval_id => Some(approval),
                _ => None,
            })
    });
    let mode = status.as_ref().and_then(Status::access_mode);
    LiveApproval {
        critical: critical(approval.as_ref(), sandboxed, mode, stays_inside),
        approval,
    }
}
