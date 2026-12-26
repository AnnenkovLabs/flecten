//! What a writing tool adds to its result: parse errors the change brought and the callers of
//! changed signatures.

use std::path::Path;

use fl_base::{BoxFuture, utf16};
use fl_ports::{PostWriteNotes, ToolContext, WrittenFile};
use fl_tool_util::{display_path, is_js_ts_file, syntax_errors_for_js_ts};

use crate::ripple::compute_ripple_checklist;

const MAX_PARSE_UNITS: usize = 512_000;
const MAX_RIPPLE_FILES: usize = 3;

/// The note on parse errors a write added to a JavaScript or TypeScript file; errors that were
/// there before do not count.
pub fn new_syntax_errors(cwd: &Path, file: &WrittenFile) -> Option<String> {
    let path = file.path.to_string_lossy();
    let after = file.after.as_deref()?;
    if !is_js_ts_file(&path) || utf16::len(after) > MAX_PARSE_UNITS {
        return None;
    }
    let errors = syntax_errors_for_js_ts(after, &path);
    if errors.is_empty() {
        return None;
    }
    let before = file
        .before
        .as_deref()
        .filter(|before| utf16::len(before) <= MAX_PARSE_UNITS)
        .map_or(0, |before| syntax_errors_for_js_ts(before, &path).len());
    if errors.len() <= before {
        return None;
    }
    let mut lines: Vec<usize> = errors.iter().map(|error| error.line).collect();
    lines.dedup();
    let near: Vec<String> = lines.iter().take(5).map(ToString::to_string).collect();
    Some(format!(
        "Syntax check: {} has {} parse error(s) after this change ({before} before), near line {}.",
        display_path(cwd, &file.path),
        errors.len(),
        near.join(", ")
    ))
}

/// The checks after a successful write.
pub struct PostWriteChecks;

impl PostWriteNotes for PostWriteChecks {
    fn post_write_notes(
        &self,
        files: Vec<WrittenFile>,
        context: ToolContext,
        lsp_reported: bool,
    ) -> BoxFuture<'static, String> {
        Box::pin(async move {
            let mut notes: Vec<String> = Vec::new();
            if !lsp_reported {
                notes.extend(
                    files
                        .iter()
                        .filter_map(|file| new_syntax_errors(&context.cwd, file)),
                );
            }
            let visited = |path: &Path| context.reads.was_read(&path.to_string_lossy());
            for file in files.iter().take(MAX_RIPPLE_FILES) {
                let (Some(before), Some(after)) = (&file.before, &file.after) else {
                    continue;
                };
                if context.signal.is_aborted() {
                    continue;
                }
                let checklist = compute_ripple_checklist(
                    &context.cwd,
                    &file.path,
                    (before, after),
                    context.diagnostics.as_deref(),
                    &visited,
                    &context.signal,
                )
                .await;
                notes.extend(checklist);
            }
            notes.join("\n\n")
        })
    }
}
