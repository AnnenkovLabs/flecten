//! Undoes the last change of the Worker. The model can choose only the last checkpoint that a tool
//! of the Worker itself made.

use std::time::Duration;

use fl_base::paths::resolve_from;
use fl_base::{Error, Result};
use fl_events::EventKind;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, ToolSafety};
use fl_ports::{CheckpointTarget, RestoreOptions, RestoreResult, SessionOptions, ToolContext};

const TIMEOUT: Duration = Duration::from_secs(15);

/// The checkpoint that a finished call of the Worker left.
pub(crate) fn checkpoint_of(event: &EventKind) -> Option<&str> {
    let EventKind::ToolFinished { call, result } = event else {
        return None;
    };
    if !matches!(
        call.name.as_str(),
        "bash" | "terminal" | "write" | "edit" | "apply_patch" | "notebook_edit"
    ) {
        return None;
    }
    let data = result.data.as_ref()?;
    let id = data["checkpointId"].as_str();
    id.or_else(|| data["checkpoint"]["id"].as_str())
        .filter(|id| !id.is_empty())
}

/// Brings the files of a checkpoint back if it is complete, belongs to the Worker and every file may
/// be written without a question.
pub(crate) async fn restore(
    id: &str,
    worker_id: &str,
    options: &SessionOptions,
    context: &ToolContext,
) -> Result<RestoreResult> {
    let result = checked_restore(id, worker_id, options, context).await;
    // Files may have changed even when it failed.
    if let Some(reads) = &options.reads {
        reads.clear();
    }
    context.reads.clear();
    result
}

async fn checked_restore(
    id: &str,
    worker_id: &str,
    options: &SessionOptions,
    context: &ToolContext,
) -> Result<RestoreResult> {
    let store = options.checkpoints.as_ref().filter(|store| {
        let workspace = store.workspace();
        workspace.is_none_or(|workspace| workspace == options.cwd)
    });
    let Some(store) = store else {
        return Err(Error::invalid("No matching Worker checkpoint"));
    };
    let signal = context.signal.with_timeout(TIMEOUT);
    let checkpoint = store.find(id).await?;
    if checkpoint.session_id.as_deref() != Some(worker_id)
        || checkpoint.finalized_at.is_none()
        || checkpoint.gap.is_some()
    {
        return Err(Error::invalid(
            "Checkpoint is incomplete or belongs to another Worker",
        ));
    }
    let boundary = match &options.security {
        Some(security) => security(),
        None => options.boundary.clone(),
    };
    let paths: Vec<String> = checkpoint.files.into_iter().map(|file| file.path).collect();
    for name in &paths {
        signal.check()?;
        let path = resolve_from(&options.cwd, name.as_ref());
        if let Some(sandbox) = &boundary.sandbox
            && !sandbox.check_write(&path).await.allowed
        {
            return Err(Error::invalid("Checkpoint contains a protected path"));
        }
        let Some(rules) = &options.permissions else {
            continue;
        };
        let path = path.to_string_lossy().into_owned();
        let cwd = options.cwd.to_string_lossy();
        let decision = rules.check(&PermissionRequest {
            paths: vec![path.clone()],
            path: Some(path),
            safety: Some(ToolSafety::Bounded),
            session_id: Some(context.session_id.to_string()),
            ..PermissionRequest::new(PermissionAction::Write, "write", &cwd)
        });
        if decision.policy != PermissionPolicy::Allow {
            return Err(Error::invalid(
                "Checkpoint needs separate authorization. Use manual undo.",
            ));
        }
    }
    signal.check()?;
    let options = RestoreOptions {
        paths: Some(paths),
        ..RestoreOptions::default()
    };
    store
        .restore(id, CheckpointTarget::Before, options, signal)
        .await
}
