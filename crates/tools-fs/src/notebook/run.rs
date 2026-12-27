//! Reading the notebook as it was read before, and writing the change.

use std::collections::BTreeMap;

use fl_base::Abort;
use fl_base::fs::write_atomic;
use fl_base::{Result, codes};
use fl_events::ToolResult;
use fl_ports::{CheckpointCapture, FileImage, ReadState, ToolContext};
use fl_tool_util::{decode_file_bytes, display_path, link_target, mutation_path};
use serde_json::json;

use super::{NotebookEdit, change_notebook};
use crate::read::refuse_unseen;
use crate::support::{failed, succeeded};

pub(super) async fn run(edit: NotebookEdit, context: ToolContext) -> Result<ToolResult> {
    match edit_file(edit, context).await {
        // The model hears every failure as the result of its call.
        Err(error) if error.code != codes::CANCELLED => Ok(failed(error.to_string())),
        result => result,
    }
}

async fn edit_file(edit: NotebookEdit, context: ToolContext) -> Result<ToolResult> {
    let name = &edit.path;
    let path = mutation_path(&context.cwd, name, None, &context.authorized_external_paths)?;
    if !path.to_string_lossy().to_lowercase().ends_with(".ipynb") {
        return Ok(failed(format!(
            "{name} is not a .ipynb file. Use edit for it."
        )));
    }
    let target = link_target(&path);
    if let Some(sandbox) = context.current_boundary().sandbox {
        for path in [&path, &target] {
            let decision = sandbox.check_write(path).await;
            if !decision.allowed {
                return Ok(failed(decision.reason));
            }
        }
    }
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        Some(std::fs::metadata(&path)?.permissions().mode() & 0o777)
    };
    #[cfg(not(unix))]
    let mode = None;
    let bytes = std::fs::read(&path)?;
    let raw = decode_file_bytes(&bytes).text;
    let full_path = path.to_string_lossy().into_owned();
    match context.reads.verify(&full_path, &raw) {
        ReadState::Current => {}
        ReadState::Unread => {
            let error = format!("{name} was not read in this session, so nothing was changed.");
            return refuse_unseen(&path, error, &context).await;
        }
        ReadState::Changed => {
            let error = format!("{name} changed after it was read, so nothing was changed.");
            return refuse_unseen(&path, error, &context).await;
        }
    }
    let change = change_notebook(&raw, &edit)?;
    let display = display_path(&context.cwd, &path);

    let mut checkpoint = None;
    let mut note = String::new();
    if let Some(checkpoints) = &context.checkpoints {
        let image = FileImage {
            content: bytes,
            mode,
        };
        // A checkpoint keeps the file itself: it follows no link.
        let file = display_path(&context.cwd, &target);
        let capture = CheckpointCapture {
            paths: vec![file.clone()],
            label: format!("notebook_edit {display}"),
            tool: "notebook_edit".into(),
            session_id: Some(context.session_id.to_string()),
            before: BTreeMap::from([(file, Some(image))]),
            ..CheckpointCapture::default()
        };
        match checkpoints.capture(capture, context.signal.clone()).await {
            Ok(taken) => checkpoint = Some(taken.id),
            Err(error) => note = format!("\nCheckpoint skipped: {error}"),
        }
    }
    write_atomic(
        &target,
        change.text.clone().into_bytes(),
        mode,
        &context.signal,
    )
    .await?;
    context.reads.record(&full_path, &change.text);
    if let (Some(id), Some(checkpoints)) = (&checkpoint, &context.checkpoints)
        && let Err(error) = checkpoints.record_after(id, None, None, Abort::new()).await
    {
        note.push_str(&format!("\nCheckpoint incomplete: {error}"));
    }
    let diff = fl_text::diff_text(&raw, &change.text);
    let mut data = json!({
        "kind": "file", "path": display, "state": "M",
        "add": diff.add, "del": diff.del, "hunks": diff.hunks,
    });
    if let Some(id) = checkpoint {
        data["checkpointId"] = id.into();
    }
    Ok(succeeded(
        format!("{display}: {}{note}", change.summary),
        data,
    ))
}
