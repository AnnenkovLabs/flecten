//! Asking the person before an effect that a rule may not allow.

use fl_base::{BoxFuture, Error, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalPrompt, PermissionAction, PermissionPolicy, PermissionRequest,
    PermissionRisk, ToolSafety,
};
use fl_ports::ToolContext;

/// What the approval card shows.
#[derive(Debug, Clone)]
pub struct Operation {
    pub tool: &'static str,
    pub action: PermissionAction,
    pub target: String,
    pub risks: Vec<PermissionRisk>,
}

/// Asks through the normal approval card; a refusal ends the call.
pub fn ask_person(context: ToolContext, operation: Operation) -> BoxFuture<'static, Result<()>> {
    Box::pin(async move {
        let (Some(engine), Some(approvals)) = (&context.permissions, &context.approvals) else {
            return Err(Error::invalid(
                "This needs the person's approval, and there is no way to ask here.",
            ));
        };
        let cwd = context.cwd.to_string_lossy();
        let request = PermissionRequest {
            target: Some(operation.target),
            risks: operation.risks,
            session_id: Some(context.owner_session().to_owned()),
            safety: Some(ToolSafety::Unbounded),
            human_only: true,
            ..PermissionRequest::new(operation.action, operation.tool, &cwd)
        };
        let decision = engine.decide(&request);
        match decision.policy {
            PermissionPolicy::Ask => {}
            PermissionPolicy::Deny => return Err(Error::invalid(decision.reason)),
            _ => return Err(Error::invalid("Ask the person in the chat first.")),
        }
        let prompt = ApprovalPrompt {
            id: decision
                .approval_id
                .ok_or_else(|| Error::invalid("Approval is required."))?,
            request,
            reason: decision.reason,
            call_id: context.call_id.as_deref().map(str::to_owned),
            human_only: true,
        };
        let outcome = approvals
            .wait(prompt, context.signal.clone(), Some(engine.clone()))
            .await?;
        match outcome.choice {
            ApprovalChoice::Deny => Err(Error::invalid("The person did not approve this.")),
            _ => Ok(()),
        }
    })
}
