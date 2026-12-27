//! What both tools do around a change: results, the file as it was, checkpoints.

use std::collections::BTreeMap;
use std::path::Path;

use fl_base::Abort;
use fl_events::ToolResult;
use fl_ports::{CheckpointCapture, FileImage, FileImages, ReadState, ToolContext, ToolSpec};
use fl_tool_util::{Encoding, SearchContext, can_read_search_path, decode_file_bytes};
use serde_json::Value;

pub(crate) fn spec(text: &str) -> ToolSpec {
    // The schemas ship with the program; a broken one is found by the tests.
    ToolSpec::parse(text).unwrap_or_else(|error| panic!("Invalid tool schema: {error}"))
}

pub(crate) fn failed(error: impl Into<String>) -> ToolResult {
    ToolResult {
        ok: false,
        error: Some(error.into()),
        ..ToolResult::default()
    }
}

pub(crate) fn succeeded(output: String, data: Value) -> ToolResult {
    ToolResult {
        ok: true,
        output,
        data: Some(data),
        ..ToolResult::default()
    }
}

/// A file before its change.
#[derive(Debug, Clone)]
pub(crate) struct Original {
    pub bytes: Vec<u8>,
    /// Decoded as reads remember it; a UTF-8 BOM stays in it.
    pub text: String,
    pub encoding: Encoding,
    pub bom_bytes: usize,
    pub mode: Option<u32>,
}

impl Original {
    pub fn read(path: &Path) -> std::io::Result<Self> {
        let info = std::fs::metadata(path)?;
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            Some(info.permissions().mode() & 0o777)
        };
        #[cfg(not(unix))]
        let mode = {
            let _ = info;
            None
        };
        let bytes = std::fs::read(path)?;
        let decoded = decode_file_bytes(&bytes);
        Ok(Self {
            bytes,
            text: decoded.text,
            encoding: decoded.encoding,
            bom_bytes: decoded.bom_bytes,
            mode,
        })
    }

    /// Why the text of this file cannot be written back without damage.
    pub fn refusal(&self, name: &str) -> Option<String> {
        let lossy = self.encoding == Encoding::Utf8 && std::str::from_utf8(&self.bytes).is_err();
        lossy.then(|| {
            format!(
                "{name} is not valid UTF-8 text; editing it would damage its other bytes. Change it with a shell command instead."
            )
        })
    }

    pub fn image(&self) -> FileImage {
        FileImage {
            content: self.bytes.clone(),
            mode: self.mode,
        }
    }
}

/// How well the model knows a file. The errors of a change quote the file, so one that the model may
/// not read has to go through `read` first.
pub(crate) async fn knowledge(
    context: &ToolContext,
    path: &Path,
    name: &str,
    original: &Original,
) -> Result<ReadState, String> {
    let state = context
        .reads
        .verify(&path.to_string_lossy(), &original.text);
    if state != ReadState::Current
        && !can_read_search_path(&SearchContext::from(context), path, "read").await
    {
        return Err(format!("Read {name} before changing it."));
    }
    Ok(state)
}

/// The checkpoint of one change and what its result has to say about it.
#[derive(Default)]
pub(crate) struct Kept {
    pub id: Option<String>,
    pub note: String,
}

impl Kept {
    /// Keeps the files under their display names; a checkpoint that fails does not stop the change.
    pub async fn capture(
        context: &ToolContext,
        tool: &str,
        label: String,
        paths: Vec<String>,
        mut before: FileImages,
    ) -> Self {
        let mut kept = Self::default();
        let Some(checkpoints) = &context.checkpoints else {
            return kept;
        };
        // A checkpoint holds files of the project only. One from outside, shown by its whole path,
        // must not cost the others their undo.
        let is_outside = |path: &String| Path::new(path).is_absolute();
        let (outside, paths): (Vec<_>, Vec<_>) = paths.into_iter().partition(is_outside);
        if !outside.is_empty() {
            before.retain(|path, _| !is_outside(path));
            kept.note = format!(
                "\nNo checkpoint for files outside the project: {}",
                outside.join(", ")
            );
            if paths.is_empty() {
                return kept;
            }
        }
        let capture = CheckpointCapture {
            paths,
            label,
            tool: tool.into(),
            session_id: Some(context.session_id.to_string()),
            before,
            ..CheckpointCapture::default()
        };
        match checkpoints.capture(capture, context.signal.clone()).await {
            Ok(taken) => kept.id = Some(taken.id),
            Err(error) => kept
                .note
                .push_str(&format!("\nCheckpoint skipped: {error}")),
        }
        kept
    }

    /// Completes the checkpoint once the files are written, even when the call was cancelled.
    pub async fn finish(&mut self, context: &ToolContext) {
        if let (Some(id), Some(checkpoints)) = (&self.id, &context.checkpoints)
            && let Err(error) = checkpoints
                .record_after(id, None::<BTreeMap<_, _>>, None, Abort::new())
                .await
        {
            self.note
                .push_str(&format!("\nCheckpoint incomplete: {error}"));
        }
    }
}

/// The parts of an output that have something to say, a blank line apart.
pub(crate) fn sections(parts: [String; 3]) -> String {
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join("\n\n")
}
