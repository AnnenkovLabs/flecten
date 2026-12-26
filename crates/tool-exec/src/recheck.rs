//! The checks of a call that need no answer from anybody: the sandbox, holds and denies.

use std::path::Path;

use fl_events::ToolResult;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest};
use fl_policy::hold_refusal;
use fl_ports::{MemoryAccess, ToolContext};
use serde_json::Value;
use url::Url;

use crate::request::shell_text;
use crate::results::{Refusal, denied, refused};

/// The answer of the sandbox of the file tools, when it refuses.
pub(crate) async fn sandbox_refusal(
    request: &PermissionRequest,
    context: &ToolContext,
) -> Option<ToolResult> {
    let policy = context.boundary.sandbox.as_ref()?;
    let refused = |reason: String| Some(refused(reason, Refusal::Sandbox));
    let checks = match request.action {
        PermissionAction::Read | PermissionAction::Write if request.tool == "memory" => {
            let access = match request.action {
                PermissionAction::Write => MemoryAccess::Write,
                _ => MemoryAccess::Read,
            };
            policy.check_memory(access).await
        }
        PermissionAction::Read | PermissionAction::Write => {
            for path in request.paths.iter().map(Path::new) {
                let check = match request.action {
                    PermissionAction::Write => policy.check_write(path).await,
                    _ => policy.check_read(path).await,
                };
                if !check.allowed {
                    return refused(check.reason);
                }
            }
            return None;
        }
        PermissionAction::Shell => {
            let folder = Path::new(&request.cwd);
            let check = policy.check_read(folder).await;
            let args = request.args.as_ref().filter(|_| check.allowed);
            match args.and_then(|args| shell_text(&request.tool, args)) {
                Some(command) => policy.check_shell(command, Some(folder)),
                None => check,
            }
        }
        PermissionAction::Network => {
            let url = request.args.as_ref().and_then(|args| args.get("url"));
            match url.and_then(Value::as_str).map(Url::parse) {
                Some(Err(_)) => return refused("Network: invalid URL.".into()),
                Some(Ok(url)) => policy.check_network(url.host_str().unwrap_or_default()),
                None => policy.check_network("web search"),
            }
        }
        _ => return None,
    };
    if checks.allowed {
        return None;
    }
    refused(checks.reason)
}

/// Checks a request against what holds now. Also called again inside the lock of a change, so that
/// a grant cannot outlive a new deny.
pub(crate) async fn recheck(
    request: Option<&PermissionRequest>,
    context: &ToolContext,
) -> Option<ToolResult> {
    if context.signal.is_aborted() {
        return Some(denied("Tool call cancelled before execution"));
    }
    let request = request?;
    if let Some(held) = hold_refusal(request) {
        return Some(denied(held));
    }
    if let Some(blocked) = sandbox_refusal(request, context).await {
        return Some(blocked);
    }
    let decision = context.permissions.as_ref()?.check(request);
    (decision.policy == PermissionPolicy::Deny).then(|| denied(decision.reason))
}
