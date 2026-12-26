//! A waiting request as the interface shows it.

use std::time::Duration;

use fl_base::json::stringify;
use fl_base::time::now_ms;
use fl_events::approval::{ApprovalArgument, ApprovalPrompt};
use fl_policy::grant_label;
use fl_ports::PermissionEngine;
use fl_proto::session_state::SessionApproval;
use serde_json::Value;

/// The card of a request that waits from now on.
pub(super) fn approval_view(
    prompt: &ApprovalPrompt,
    authority: Option<&dyn PermissionEngine>,
    timeout: Duration,
) -> SessionApproval {
    let request = &prompt.request;
    let created_at = now_ms();
    let human_only =
        prompt.human_only || authority.is_some_and(|engine| engine.check(request).human_only);
    let arguments = request
        .args
        .iter()
        .flatten()
        .map(|(name, value)| ApprovalArgument {
            name: name.clone(),
            value: match value {
                Value::String(text) => text.clone(),
                other => stringify(other),
            },
        });
    SessionApproval {
        id: prompt.id.clone(),
        action: request.action.as_str().to_owned(),
        tool: request.tool.clone(),
        target: request.target.clone().unwrap_or_default(),
        reason: prompt.reason.clone(),
        human_only: human_only.then_some(true),
        risks: (!request.risks.is_empty()).then(|| request.risks.clone()),
        call_id: prompt.call_id.clone().filter(|id| !id.is_empty()),
        created_at,
        expires_at: created_at
            .saturating_add(i64::try_from(timeout.as_millis()).unwrap_or(i64::MAX)),
        cwd: Some(request.cwd.clone()),
        paths: (!request.paths.is_empty()).then(|| request.paths.clone()),
        request_reason: request.reason.clone().filter(|reason| !reason.is_empty()),
        grant_label: Some(grant_label(request)),
        arguments: Some(arguments.collect()),
        actor: request.actor.clone().filter(|actor| !actor.is_empty()),
    }
}
