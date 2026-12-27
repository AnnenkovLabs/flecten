//! What a path is, and the read that fits it.

use fl_base::Result;
use fl_events::ToolResult;
use fl_events::image::image_media_type;
use fl_events::media::is_pdf;
use fl_ports::ToolContext;
use fl_tool_util::{
    SAMPLE_BYTES, decode_file_bytes, detect_encoding, resolve_tool_path, sample_file,
    windows_reserved_path_error,
};

use super::text::{Request, read_text};
use super::{ReadArgs, directory, image, line_slice, notebook, pdf, suggest};
use crate::support::failed;

pub(super) const MAX_FULL_READ_BYTES: u64 = 20 * 1024 * 1024;
pub(super) const ABORTED: &str = "Read aborted";

pub(super) async fn run(args: ReadArgs, context: ToolContext) -> Result<ToolResult> {
    if context.signal.is_aborted() {
        return Ok(failed(ABORTED));
    }
    if let Some(reserved) = windows_reserved_path_error(&args.path, cfg!(windows)) {
        return Ok(failed(reserved));
    }
    let path = resolve_tool_path(&context.cwd, &args.path);
    let Ok(info) = std::fs::metadata(&path) else {
        let suggestions = suggest::missing_path(&context.cwd, &path);
        let stop = if args.path.ends_with('.') { "" } else { "." };
        let hint = if suggestions.is_empty() {
            String::new()
        } else {
            format!(" Did you mean: {}?", suggestions.join(", "))
        };
        return Ok(failed(format!("File not found: {}{stop}{hint}", args.path)));
    };
    let limit_lines = context.limits.read_limit_lines;
    let asked_offset = args
        .offset
        .filter(|&offset| offset > 0)
        .map_or(1, |o| o as usize);
    let asked_limit = args.limit.filter(|&limit| limit > 0).unwrap_or(limit_lines);
    if info.is_dir() {
        return directory::read(&path, &context, asked_offset, asked_limit);
    }
    if !info.is_file() {
        return Ok(failed(format!(
            "{} is not a regular file (FIFO or device); refusing to read it",
            args.path
        )));
    }
    if fl_events::media::recording_type(&path).is_some() {
        return crate::media_read::metadata(path, context).await;
    }
    let Ok(sample) = sample_file(&path, info.len(), SAMPLE_BYTES) else {
        return Ok(failed(format!("Cannot read {}", args.path)));
    };
    if image_media_type(&sample).is_some() {
        return image::read(&path, args.focus, &context).await;
    }
    if is_pdf(&args.path, &sample) {
        return pdf::read(
            &path,
            &context,
            args.pages.as_deref(),
            asked_offset,
            asked_limit,
        )
        .await;
    }
    let detected = detect_encoding(&sample);
    if detected.binary {
        return Ok(failed(format!(
            "{} looks binary (non-text bytes in the first {SAMPLE_BYTES} bytes); refusing to read it",
            args.path
        )));
    }

    let mut notes = Vec::new();
    let tail = args
        .offset
        .filter(|&offset| offset < 0)
        .map(|offset| offset.unsigned_abs() as usize);
    let mut limit = match tail {
        Some(tail) => Some(tail.min(args.limit.unwrap_or(limit_lines))),
        None => args.limit,
    };
    if limit.is_none_or(|limit| limit < 1) {
        if args.limit == Some(0) {
            notes.push("Note: limit 0 was treated as the default.");
        }
        limit = Some(limit_lines);
    }
    if args.offset == Some(0) {
        notes.push("Note: offset 0 was treated as 1.");
    }
    let max_bytes = context.limits.max_output_bytes;
    let request = Request {
        offset: asked_offset,
        limit: limit.unwrap_or(limit_lines),
        tail,
        head_budget: if max_bytes > 512 {
            max_bytes - 256
        } else {
            max_bytes
        },
    };
    let small = info.len() <= MAX_FULL_READ_BYTES;
    if let Some(character_offset) = args.character_offset {
        return line_slice::read(
            &path,
            &context,
            detected,
            request.offset,
            character_offset,
            request.head_budget,
        );
    }
    if small && path.to_string_lossy().to_lowercase().ends_with(".ipynb") {
        let text = decode_file_bytes(&std::fs::read(&path)?).text;
        if let Some(formatted) = notebook::format(text.strip_prefix('\u{feff}').unwrap_or(&text)) {
            context.reads.record(&path.to_string_lossy(), &text);
            return Ok(notebook::result(&formatted, &path, &context, request));
        }
    }
    read_text(path, detected, small, request, notes, context).await
}
