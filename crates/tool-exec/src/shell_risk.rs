//! What a shell command destroys that nobody can undo.

use std::path::Path;

use fl_base::Result;
use fl_events::approval::PermissionRisk;
use fl_policy::{
    DestructiveMatch, DestructiveReach, TargetVerdict, classify_targets, find_destructive,
};
use fl_ports::ToolContext;

const MB: u64 = 1024 * 1024;

/// Rounded, and never zero.
fn megabytes(bytes: u64) -> String {
    format!("{} MB", ((bytes + MB / 2) / MB).max(1))
}

/// Why a checkpoint cannot bring back what a match destroys; `None` when it can.
async fn uncovered(
    found: &DestructiveMatch,
    cwd: &Path,
    context: &ToolContext,
    snapshots_off: Option<&str>,
) -> Result<Option<String>> {
    if found.rule.reach == DestructiveReach::Outside {
        return Ok(Some(
            "affects state outside the workspace (remote, history, system, or external data); cannot be undone.".into(),
        ));
    }
    if let Some(reason) = snapshots_off {
        return Ok(Some(format!("cannot be undone: {reason}.")));
    }
    let mut inside = Vec::new();
    for verdict in classify_targets(found, cwd, &context.cwd) {
        let reason = match verdict {
            TargetVerdict::Inside { path, .. } => {
                inside.push(path);
                continue;
            }
            TargetVerdict::Unknown { word } => {
                format!("target \"{word}\" is resolved at runtime; undo is not guaranteed.")
            }
            TargetVerdict::Outside { path } => format!(
                "path \"{}\" is outside the workspace; cannot be undone.",
                path.display()
            ),
            TargetVerdict::GitDir { .. } => {
                "may delete .git, which is not covered by snapshots.".into()
            }
        };
        return Ok(Some(reason));
    }
    let Some(checkpoints) = context
        .shell_checkpoints
        .as_ref()
        .filter(|_| !inside.is_empty())
    else {
        return Ok(None);
    };
    let ignored = checkpoints.ignored(&inside).await?;
    if let Some(path) = ignored.unsaved {
        return Ok(Some(format!(
            "\"{path}\" is too large for a snapshot; cannot be undone."
        )));
    }
    let limits = checkpoints.limits();
    Ok(ignored.over.then(|| {
        format!(
            "ignored files ({}+ files, {}) exceed snapshot limits ({} files, {}).",
            ignored.files,
            megabytes(ignored.bytes),
            limits.max_files,
            megabytes(limits.max_bytes)
        )
    }))
}

/// The destructive operations of a command the user has to confirm: all that reach outside the
/// workspace, and deletes in it that a checkpoint cannot cover. The command starts in `cwd`.
pub(crate) async fn shell_risks(
    command: &str,
    cwd: &Path,
    context: &ToolContext,
) -> Result<Vec<PermissionRisk>> {
    let found: Vec<_> = find_destructive(command)
        .into_iter()
        .filter(|found| found.rule.confirm)
        .collect();
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let snapshots_off = match &context.shell_checkpoints {
        Some(checkpoints) => checkpoints.status().await,
        None => Some("shell snapshots disabled".into()),
    };
    let mut risks: Vec<PermissionRisk> = Vec::new();
    for found in &found {
        let rule = found.rule;
        if risks.iter().any(|risk| risk.id == rule.id) {
            continue;
        }
        let detail = uncovered(found, cwd, context, snapshots_off.as_deref()).await?;
        risks.extend(detail.map(|detail| PermissionRisk {
            id: rule.id.clone(),
            label: rule.label.to_owned(),
            detail,
        }));
    }
    Ok(risks)
}
