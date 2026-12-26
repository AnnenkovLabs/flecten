//! One call of `edit`: checks the file, changes it and reports what the change broke.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::fs::write_atomic;
use fl_base::{Result, paths::canonical_existing_path};
use fl_events::ToolResult;
use fl_ports::{PostWriteNotes, ReadState, ToolContext, WrittenFile};
use fl_tool_util::{
    changed_by, decode_file_bytes, display_path, encode_file_text, format_diagnostic_delta,
    mutation_path,
};
use serde_json::json;

use super::EditArgs;
use super::plan::plan;
use crate::support::{Kept, Original, failed, sections, succeeded};

/// The file a path leads to, which a link must keep pointing at.
pub(crate) fn link_target(path: &Path) -> PathBuf {
    let link = std::fs::symlink_metadata(path).is_ok_and(|info| info.file_type().is_symlink());
    link.then(|| canonical_existing_path(path).ok())
        .flatten()
        .unwrap_or_else(|| path.to_owned())
}

/// The path the change is written to, and the file as it is, if the model may change it.
async fn prepare(
    args: &EditArgs,
    context: &ToolContext,
) -> std::result::Result<(PathBuf, PathBuf, Original), String> {
    let name = &args.path;
    let path = mutation_path(
        &context.cwd,
        name,
        args.why.as_deref(),
        &context.authorized_external_paths,
    )
    .map_err(|error| error.to_string())?;
    let target = link_target(&path);
    if let Some(sandbox) = context.current_boundary().sandbox {
        for path in [&path, &target] {
            let decision = sandbox.check_write(path).await;
            if !decision.allowed {
                return Err(decision.reason);
            }
        }
    }
    let cannot = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound => format!("File not found: {name}"),
        _ => format!("Cannot read {name}: {error}"),
    };
    if !std::fs::metadata(&path).map_err(cannot)?.is_file() {
        return Err(format!("{name} is not a regular file"));
    }
    let original = Original::read(&path).map_err(cannot)?;
    match context
        .reads
        .verify(&path.to_string_lossy(), &original.text)
    {
        ReadState::Current => {}
        ReadState::Unread => {
            return Err(format!(
                "Read {name} before editing it. The file must be read in this session."
            ));
        }
        ReadState::Changed => {
            let display = display_path(&context.cwd, &path);
            let by = changed_by(
                context.checkpoints.as_deref(),
                Some(&context.session_id),
                &path,
                &display,
            )
            .await;
            return Err(format!(
                "{name} changed after it was read. Read it again before editing.{by}"
            ));
        }
    }
    match original.refusal(name) {
        Some(refusal) => Err(refusal),
        None => Ok((path, target, original)),
    }
}

pub(super) async fn run(
    args: EditArgs,
    context: ToolContext,
    notes: Arc<dyn PostWriteNotes>,
) -> Result<ToolResult> {
    let (path, target, original) = match prepare(&args, &context).await {
        Ok(ready) => ready,
        Err(error) => return Ok(failed(error)),
    };
    let bom = original.text.starts_with('\u{feff}');
    let body = original
        .text
        .strip_prefix('\u{feff}')
        .unwrap_or(&original.text);
    let planned = match plan(&args, body) {
        Ok(planned) => planned,
        Err(error) => return Ok(failed(error)),
    };
    if planned.body == body {
        return Ok(failed("The edit leaves the file unchanged"));
    }
    let text = if bom {
        format!("\u{feff}{}", planned.body)
    } else {
        planned.body.clone()
    };
    let display = display_path(&context.cwd, &path);
    let paths = [path.clone()];
    let diagnostics_before = match &context.diagnostics {
        Some(diagnostics) => {
            diagnostics
                .before_write(&paths, context.signal.clone())
                .await?
        }
        None => BTreeMap::new(),
    };
    let mut kept = Kept::capture(
        &context,
        "edit",
        format!("edit {display}"),
        vec![display.clone()],
        BTreeMap::from([(display.clone(), Some(original.image()))]),
    )
    .await;

    let payload = encode_file_text(&text, original.encoding, original.bom_bytes);
    // Remembered as a later read decodes it.
    let recorded = decode_file_bytes(&payload).text;
    if let Err(error) = write_atomic(&target, payload, original.mode, &context.signal).await {
        // The error of the file system alone: its wrapper says "Cannot write" a second time.
        let cause = error.io_error().map(ToString::to_string);
        let cause = cause.unwrap_or_else(|| error.to_string());
        return Ok(failed(format!("Cannot write {}: {cause}", args.path)));
    }
    context.reads.record(&path.to_string_lossy(), &recorded);
    kept.finish(&context).await;

    // The file is written: a failing check must not report the edit as failed.
    let delta = match &context.diagnostics {
        Some(diagnostics) => diagnostics
            .after_write(&paths, diagnostics_before, context.signal.clone())
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let diagnostics_text = format_diagnostic_delta(&context.cwd, &delta);
    let diff = fl_text::diff_text(body, &planned.body);
    let summary = format!(
        "Edited {display}: {} {}{}, +{} -{}.{}",
        planned.count, planned.unit, planned.label, diff.add, diff.del, kept.note
    );
    let file = WrittenFile {
        path,
        before: Some(body.to_owned()),
        after: Some(planned.body),
    };
    let review = notes
        .post_write_notes(vec![file], context, !delta.is_empty())
        .await;
    let mut data = json!({
        "kind": "file", "path": display, "state": "M",
        "add": diff.add, "del": diff.del, "hunks": diff.hunks,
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
