//! One call of `edit`: checks the file, changes it and reports what the change broke.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use fl_base::Result;
use fl_base::fs::write_atomic;
use fl_events::ToolResult;
use fl_ports::{PostWriteNotes, ReadState, ToolContext, WrittenFile};
use fl_tool_util::{
    changed_by, decode_file_bytes, display_path, encode_file_text, format_diagnostic_delta,
    link_target, mutation_path,
};
use serde_json::json;

use super::EditArgs;
use super::plan::{Planned, plan};
use crate::support::{Kept, Original, failed, knowledge, sections, succeeded};

/// The path the change is written to, the file as it is and its new text, if the model may make this
/// change. The old text is the proof that the model knows the place, wherever it saw it: a file it
/// did not read, or that changed since, takes any edit whose whole old text is still there.
async fn prepare(
    args: &EditArgs,
    context: &ToolContext,
) -> std::result::Result<(PathBuf, PathBuf, Original, Planned), String> {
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
    let known = knowledge(context, &path, name, &original).await?;
    if let Some(refusal) = original.refusal(name) {
        return Err(refusal);
    }
    let body = original.text.strip_prefix('\u{feff}');
    let planned = plan(args, body.unwrap_or(&original.text));
    let cause = match planned {
        Ok(planned) if known == ReadState::Current || !planned.guessed => {
            return Ok((path, target, original, planned));
        }
        Ok(_) => "The edit names its place only roughly.".to_owned(),
        Err(error) => error,
    };
    Err(match known {
        ReadState::Current => cause,
        ReadState::Unread => format!(
            "{name} was not read in this session. Read it and edit its current text. {cause}"
        ),
        ReadState::Changed => {
            let by = changed_by(
                context.checkpoints.as_deref(),
                Some(&context.session_id),
                &path,
                &display_path(&context.cwd, &path),
            )
            .await;
            format!(
                "{name} changed after it was read.{by} Read it again and edit its current text. {cause}"
            )
        }
    })
}

pub(super) async fn run(
    args: EditArgs,
    context: ToolContext,
    notes: Arc<dyn PostWriteNotes>,
) -> Result<ToolResult> {
    let (path, target, original, planned) = match prepare(&args, &context).await {
        Ok(ready) => ready,
        Err(error) => return Ok(failed(error)),
    };
    let bom = original.text.starts_with('\u{feff}');
    let body = original
        .text
        .strip_prefix('\u{feff}')
        .unwrap_or(&original.text);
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
    // A checkpoint keeps the file itself: it follows no link.
    let file = display_path(&context.cwd, &target);
    let mut kept = Kept::capture(
        &context,
        "edit",
        format!("edit {display}"),
        vec![file.clone()],
        BTreeMap::from([(file, Some(original.image()))]),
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
    context
        .reads
        .record_change(&path.to_string_lossy(), &original.text, &recorded);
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
