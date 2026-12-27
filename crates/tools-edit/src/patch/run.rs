//! One call of `apply_patch`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use fl_base::Result;
use fl_events::ToolResult;
use fl_ports::{PostWriteNotes, ToolContext, WrittenFile};
use fl_text::parse_apply_patch;
use fl_tool_util::{decode_file_bytes, display_path, format_diagnostic_delta};
use serde_json::{Value, json};

use super::PatchArgs;
use super::commit::commit;
use super::plan::{Plan, plan};
use crate::support::{Kept, failed, sections, succeeded};

pub(super) async fn run(
    args: PatchArgs,
    context: ToolContext,
    notes: Arc<dyn PostWriteNotes>,
) -> Result<ToolResult> {
    let files = match parse_apply_patch(&args.patch) {
        Ok(files) => files,
        Err(error) => return Ok(failed(error)),
    };
    let Plan { changes, summaries } = match plan(&files, args.why.as_deref(), &context).await {
        Ok(plan) => plan,
        Err(error) => return Ok(failed(error)),
    };

    let existing: Vec<_> = changes
        .iter()
        .filter(|change| change.previous.is_some() && change.content.is_some())
        .map(|change| change.path.clone())
        .collect();
    let written: Vec<_> = changes
        .iter()
        .filter(|change| change.content.is_some())
        .map(|change| change.path.clone())
        .collect();
    let diagnostics_before = match &context.diagnostics {
        Some(diagnostics) => {
            diagnostics
                .before_write(&existing, context.signal.clone())
                .await?
        }
        None => BTreeMap::new(),
    };
    // A checkpoint keeps the files themselves: it follows no link.
    let file = |target: &Path| display_path(&context.cwd, target);
    let mut kept = Kept::capture(
        &context,
        "apply_patch",
        format!("apply_patch {} file(s)", files.len()),
        changes.iter().map(|change| file(&change.target)).collect(),
        changes
            .iter()
            .map(|change| {
                let image = change.previous.as_ref().map(|previous| previous.image());
                (file(&change.target), image)
            })
            .collect(),
    )
    .await;

    let signal = context.signal.clone();
    let job = fl_base::task::blocking(
        "apply patch",
        Box::new(move || commit(&changes, &signal).map(|()| changes)),
    );
    let changes = match job.await {
        Ok(changes) => changes,
        Err(error) => return Ok(failed(error.to_string())),
    };
    for change in &changes {
        let path = change.path.to_string_lossy();
        match change.payload() {
            // Remembered as a later read decodes it.
            Some(payload) => {
                let after = decode_file_bytes(&payload).text;
                match &change.previous {
                    Some(before) => context.reads.record_change(&path, &before.text, &after),
                    None if change.known => context.reads.record(&path, &after),
                    None => {}
                }
            }
            None => context.reads.forget(&path),
        }
    }
    kept.finish(&context).await;

    // The files are written: a failing check must not report the patch as failed.
    let delta = match &context.diagnostics {
        Some(diagnostics) => diagnostics
            .after_write(&written, diagnostics_before, context.signal.clone())
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let diagnostics_text = format_diagnostic_delta(&context.cwd, &delta);

    let (mut add, mut del) = (0, 0);
    let mut lines = Vec::new();
    let mut listed = Vec::new();
    for file in &summaries {
        let diff = fl_text::diff_text(&file.before, &file.after);
        add += diff.add;
        del += diff.del;
        let label = match &file.from {
            Some(from) => format!("{from} -> {}", file.path),
            None => file.path.clone(),
        };
        lines.push(format!(
            "{} {label} (+{} -{})",
            file.state, diff.add, diff.del
        ));
        let mut entry = json!({ "path": file.path });
        if let Some(from) = &file.from {
            entry["from"] = from.as_str().into();
        }
        entry["state"] = file.state.into();
        entry["add"] = diff.add.into();
        entry["del"] = diff.del.into();
        entry["hunks"] = json!(diff.hunks);
        listed.push(entry);
    }
    let summary = format!(
        "Applied patch to {} file(s) (+{add} -{del})\n{}{}",
        summaries.len(),
        lines.join("\n"),
        kept.note
    );
    let files = changes
        .into_iter()
        .map(|change| WrittenFile {
            path: change.path,
            before: change.previous.map(|previous| previous.text),
            after: change.content,
        })
        .collect();
    let review = notes
        .post_write_notes(files, context, !delta.is_empty())
        .await;
    let mut data = json!({
        "kind": "patch", "files": Value::Array(listed), "add": add, "del": del,
    });
    if let Some(id) = kept.id {
        data["checkpointId"] = id.into();
    }
    if !delta.is_empty() {
        data["diagnostics"] = json!(delta);
    }
    Ok(succeeded(
        sections([summary, diagnostics_text, review]),
        data,
    ))
}
