//! Whether a search may show a file that it walked into.

use std::path::Path;
use std::sync::Arc;

use fl_base::Abort;
use fl_base::paths::canonical_existing_path;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, ToolSafety};
use fl_ports::{PermissionEngine, SandboxPolicy, ToolContext};

/// The part of a call that decides what a search may show.
#[derive(Clone)]
pub struct SearchContext<'a> {
    pub cwd: &'a Path,
    pub signal: &'a Abort,
    pub permissions: Option<&'a dyn PermissionEngine>,
    pub sandbox: Option<Arc<dyn SandboxPolicy>>,
    pub session_id: Option<&'a str>,
}

impl<'a> From<&'a ToolContext> for SearchContext<'a> {
    fn from(context: &'a ToolContext) -> Self {
        Self {
            cwd: &context.cwd,
            signal: &context.signal,
            permissions: context.permissions.as_deref(),
            sandbox: context.current_boundary().sandbox,
            session_id: Some(&context.session_id),
        }
    }
}

/// Search consent covers traversal, but never a denied descendant or a protected file.
pub async fn can_read_search_path(context: &SearchContext<'_>, path: &Path, tool: &str) -> bool {
    if context.signal.is_aborted() {
        return false;
    }
    if let Some(sandbox) = &context.sandbox
        && !sandbox.check_read(path).await.allowed
    {
        return false;
    }
    let Ok(canonical) = canonical_existing_path(path) else {
        return false;
    };
    let Some(permissions) = context.permissions else {
        return true;
    };
    let cwd = context.cwd.to_string_lossy();
    let second = (canonical != path).then_some(canonical.as_path());
    std::iter::once(path).chain(second).all(|resource| {
        let mut request = PermissionRequest::new(PermissionAction::Read, tool, &cwd);
        request.path = Some(resource.to_string_lossy().into_owned());
        request.safety = Some(ToolSafety::Bounded);
        request.session_id = context.session_id.map(str::to_owned);
        let decision = permissions.check(&request);
        decision.policy != PermissionPolicy::Deny && !decision.human_only
    })
}
