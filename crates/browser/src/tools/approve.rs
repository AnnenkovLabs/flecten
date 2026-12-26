//! The normal approval card, for a step inside a browser tool.

use std::sync::Arc;

use fl_base::{Error, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalPrompt, PermissionAction, PermissionPolicy, PermissionRequest,
    PermissionRisk, ToolSafety,
};
use fl_ports::ToolContext;

fn cannot_ask() -> Error {
    Error::invalid("This needs the person's approval, and there is no way to ask here.")
}

/// A rule or the full mode that already allows it lets it go on without a question; only a refusal
/// is an error.
pub(crate) async fn approve(
    context: &ToolContext,
    tool: &str,
    target: String,
    risks: Vec<PermissionRisk>,
) -> Result<()> {
    let engine = context.permissions.as_ref().ok_or_else(cannot_ask)?;
    let cwd = context.cwd.to_string_lossy();
    let request = PermissionRequest {
        target: Some(target),
        risks,
        session_id: Some(context.owner_session().to_owned()),
        safety: Some(ToolSafety::Unbounded),
        human_only: true,
        ..PermissionRequest::new(PermissionAction::Network, tool, &cwd)
    };
    let decision = engine.decide(&request);
    match decision.policy {
        PermissionPolicy::Deny => return Err(Error::invalid(decision.reason)),
        PermissionPolicy::Ask => {}
        PermissionPolicy::Allow | PermissionPolicy::Auto => return Ok(()),
    }
    let gate = context.approvals.as_ref().zip(decision.approval_id);
    let (approvals, id) = gate.ok_or_else(cannot_ask)?;
    let prompt = ApprovalPrompt {
        id,
        request,
        reason: decision.reason,
        call_id: context.call_id.as_deref().map(str::to_owned),
        human_only: decision.human_only,
    };
    let answer = approvals.wait(prompt, context.signal.clone(), Some(Arc::clone(engine)));
    if answer.await?.choice == ApprovalChoice::Deny {
        return Err(Error::invalid("The person did not approve this."));
    }
    Ok(())
}
