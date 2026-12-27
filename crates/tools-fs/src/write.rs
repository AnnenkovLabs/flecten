//! The `write` tool: creates or replaces a whole file.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use fl_base::Abort;
use fl_base::fs::write_atomic;
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::{
    CheckpointCapture, FileImage, PostWriteNotes, ReadState, Tool, ToolContext, ToolSpec,
    WrittenFile,
};
use fl_tool_util::{
    Encoding, changed_by, decode_file_bytes, display_path, encode_file_text,
    format_diagnostic_delta, link_target, mutation_path,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::read::refuse_unseen;
use crate::support::{arguments, failed, spec, succeeded};

#[derive(Deserialize)]
struct WriteArgs {
    path: String,
    content: String,
    #[serde(default)]
    why: Option<String>,
}

struct Write {
    spec: ToolSpec,
    notes: Arc<dyn PostWriteNotes>,
}

impl Tool for Write {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let notes = self.notes.clone();
        Box::pin(async move { run(arguments(args)?, context, notes).await })
    }
}

/// Creates a file or replaces its contents; `notes` adds what the change broke.
pub fn write_tool(notes: Arc<dyn PostWriteNotes>) -> Arc<dyn Tool> {
    Arc::new(Write {
        spec: spec(&fl_base::schema!("tools/write.json")),
        notes,
    })
}

struct Existing {
    bytes: Vec<u8>,
    text: String,
    encoding: Encoding,
    bom_bytes: usize,
    mode: Option<u32>,
}

/// The file that the write replaces, or why it must not.
fn existing(path: &Path, name: &str) -> std::result::Result<Option<Existing>, String> {
    let cannot = |error: std::io::Error| format!("Cannot read {name} before writing: {error}");
    let info = match std::fs::metadata(path) {
        Ok(info) => info,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(cannot(error)),
    };
    if info.is_dir() {
        return Err(format!("{name} is a directory"));
    }
    if !info.is_file() {
        return Err(format!("{name} is not a regular file"));
    }
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        Some(info.permissions().mode() & 0o777)
    };
    #[cfg(not(unix))]
    let mode = None;
    let bytes = std::fs::read(path).map_err(cannot)?;
    let decoded = decode_file_bytes(&bytes);
    Ok(Some(Existing {
        bytes,
        text: decoded.text,
        encoding: decoded.encoding,
        bom_bytes: decoded.bom_bytes,
        mode,
    }))
}

async fn run(
    args: WriteArgs,
    context: ToolContext,
    notes: Arc<dyn PostWriteNotes>,
) -> Result<ToolResult> {
    let WriteArgs {
        path: name,
        content,
        why,
    } = args;
    let path = match mutation_path(
        &context.cwd,
        &name,
        why.as_deref(),
        &context.authorized_external_paths,
    ) {
        Ok(path) => path,
        Err(error) => return Ok(failed(error.to_string())),
    };
    let target = link_target(&path);
    if let Some(sandbox) = context.current_boundary().sandbox {
        for path in [&path, &target] {
            let decision = sandbox.check_write(path).await;
            if !decision.allowed {
                return Ok(failed(decision.reason));
            }
        }
    }
    let previous = match existing(&path, &name) {
        Ok(previous) => previous,
        Err(error) => return Ok(failed(error)),
    };
    let full_path = path.to_string_lossy().into_owned();
    let display = display_path(&context.cwd, &path);
    if let Some(previous) = &previous {
        match context.reads.verify(&full_path, &previous.text) {
            ReadState::Current => {}
            ReadState::Unread => {
                let error = format!(
                    "{name} already exists and was not read in this session, so nothing was written."
                );
                return refuse_unseen(&path, error, &context).await;
            }
            ReadState::Changed => {
                let by = changed_by(
                    context.checkpoints.as_deref(),
                    Some(&context.session_id),
                    &path,
                    &display,
                )
                .await;
                let error =
                    format!("{name} changed since it was read, so nothing was written.{by}");
                return refuse_unseen(&path, error, &context).await;
            }
        }
    }

    let paths = [path.clone()];
    let diagnostics_before = match (&previous, &context.diagnostics) {
        (Some(_), Some(diagnostics)) => {
            diagnostics
                .before_write(&paths, context.signal.clone())
                .await?
        }
        _ => BTreeMap::new(),
    };
    let mut checkpoint = None;
    let mut checkpoint_note = String::new();
    if let Some(checkpoints) = &context.checkpoints {
        let image = previous.as_ref().map(|previous| FileImage {
            content: previous.bytes.clone(),
            mode: previous.mode,
        });
        // A checkpoint keeps the file itself: it follows no link.
        let file = display_path(&context.cwd, &target);
        let capture = CheckpointCapture {
            paths: vec![file.clone()],
            label: format!("write {display}"),
            tool: "write".into(),
            session_id: Some(context.session_id.to_string()),
            before: BTreeMap::from([(file, image)]),
            ..CheckpointCapture::default()
        };
        match checkpoints.capture(capture, context.signal.clone()).await {
            Ok(taken) => checkpoint = Some(taken.id),
            Err(error) => checkpoint_note = format!("\nCheckpoint skipped: {error}"),
        }
    }

    // A file keeps its CRLF line ends.
    let windows_lines = previous
        .as_ref()
        .is_some_and(|previous| previous.text.contains("\r\n"));
    let written = if windows_lines && !content.contains("\r\n") {
        content.replace('\n', "\r\n")
    } else {
        content.clone()
    };
    let (payload, mode) = match &previous {
        Some(previous) => (
            encode_file_text(&written, previous.encoding, previous.bom_bytes),
            previous.mode,
        ),
        None => (written.clone().into_bytes(), None),
    };
    // Remembered as a later read decodes it, byte order mark included.
    let recorded = decode_file_bytes(&payload).text;
    if let Err(error) = write_atomic(&target, payload, mode, &context.signal).await {
        // The error of the file system alone: its wrapper says "Cannot write" a second time.
        let cause = error.io_error().map(ToString::to_string);
        let cause = cause.unwrap_or_else(|| error.to_string());
        return Ok(failed(format!("Cannot write {name}: {cause}")));
    }
    context.reads.record(&full_path, &recorded);

    if let (Some(id), Some(checkpoints)) = (&checkpoint, &context.checkpoints)
        && let Err(error) = checkpoints.record_after(id, None, None, Abort::new()).await
    {
        checkpoint_note.push_str(&format!("\nCheckpoint incomplete: {error}"));
    }

    let delta = match &context.diagnostics {
        Some(diagnostics) => {
            diagnostics
                .after_write(&paths, diagnostics_before, context.signal.clone())
                .await?
        }
        None => Vec::new(),
    };
    let diagnostics_text = format_diagnostic_delta(&context.cwd, &delta);
    let previous_text = previous.as_ref().map(|previous| previous.text.as_str());
    let diff = fl_text::diff_text(previous_text.unwrap_or_default(), &content);
    let summary = format!(
        "Wrote {display} ({} bytes, +{} -{}).{checkpoint_note}",
        content.len(),
        diff.add,
        diff.del
    );
    let file = WrittenFile {
        path,
        before: previous.as_ref().map(|previous| previous.text.clone()),
        after: Some(written),
    };
    let review = notes
        .post_write_notes(vec![file], context, !delta.is_empty())
        .await;
    let output = [summary, diagnostics_text, review]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut data = json!({
        "kind": "file", "path": display,
        "state": if previous.is_some() { "M" } else { "A" },
        "add": diff.add, "del": diff.del, "hunks": diff.hunks,
    });
    if let Some(id) = checkpoint {
        data["checkpointId"] = id.into();
    }
    if !delta.is_empty() {
        data["diagnostics"] = json!(delta);
    }
    Ok(succeeded(output, data))
}
