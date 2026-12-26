//! What the model gets back after a compaction, so that it does not wake up blind: the approved
//! plan, the checklist and the files it worked with last.

use std::path::Path;

use fl_base::markdown::markdown_data;
use fl_base::redact::Redactor;
use fl_base::strings::trim;
use fl_base::{paths, task, utf16};
use fl_events::Message;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, ToolSafety};
use fl_ports::ToolContext;

use crate::carried_plan::carried_plan;
use crate::options::CompactionOptions;
use crate::sizes::text_tokens;

const MAX_FILES: usize = 5;
const MAX_LINES: usize = 120;
const MAX_LINE_CHARS: usize = 240;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_TOKENS: u64 = 8_000;
const MIN_TOKENS: u64 = 256;
/// With less room than this no excerpt is worth reading.
const MIN_FILE_TOKENS: u64 = 200;

fn latest_checklist(messages: &[Message]) -> Option<&str> {
    messages
        .iter()
        .rev()
        .filter_map(Message::as_tool)
        .filter(|result| result.name == "todo" && result.is_error != Some(true))
        .map(|result| trim(&result.content))
        .find(|text| !text.is_empty())
}

/// Removes known secrets, and what the protection of the provider keeps from it.
fn scrub(text: &str, options: &CompactionOptions) -> String {
    let context = &options.tool_context;
    let clean = Redactor::new(&context.secrets).string(text).into_owned();
    let protection = options.provider.protection();
    match protection.or(context.provider_protection.as_ref()) {
        Some(protection) => protection.vault().protect_text(&clean),
        None => clean,
    }
}

/// Whether the session may still read the file.
async fn readable(path: &str, context: &ToolContext) -> bool {
    if let Some(sandbox) = context.current_boundary().sandbox
        && !sandbox.check_read(Path::new(path)).await.allowed
    {
        return false;
    }
    let Some(permissions) = &context.permissions else {
        return true;
    };
    let cwd = context.cwd.to_string_lossy();
    let mut request = PermissionRequest::new(PermissionAction::Read, "read", &cwd);
    request.path = Some(path.to_owned());
    request.paths = vec![path.to_owned()];
    request.safety = Some(ToolSafety::Bounded);
    permissions.check(&request).policy != PermissionPolicy::Deny
}

/// The start of a text file with numbered lines, or nothing for any other file.
async fn excerpt(path: &str, options: &CompactionOptions) -> Option<String> {
    let context = &options.tool_context;
    if !readable(path, context).await {
        return None;
    }
    let file = paths::resolve(Path::new(path));
    let shown = paths::relative_posix(&paths::resolve(&context.cwd), &file);
    let read = move || {
        let regular = std::fs::metadata(&file).is_ok_and(|info| info.is_file());
        Ok(match regular {
            true => fl_base::fs::read_text(&file, MAX_FILE_BYTES).ok(),
            false => None,
        })
    };
    let text = task::blocking("restore file", Box::new(read))
        .await
        .ok()??;
    if text.is_empty() || text.contains('\0') {
        return None;
    }
    let text = scrub(text.strip_prefix('\u{feff}').unwrap_or(&text), options);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut numbered: Vec<String> = Vec::new();
    for (index, line) in lines.iter().take(MAX_LINES).enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let head = utf16::head(line, MAX_LINE_CHARS);
        let more = if head.len() < line.len() { "..." } else { "" };
        numbered.push(format!("{}: {head}{more}", index + 1));
    }
    if lines.len() > MAX_LINES {
        numbered.push(format!(
            "[... {} more lines; use read with offset={}]",
            lines.len() - MAX_LINES,
            MAX_LINES + 1
        ));
    }
    let shown = shown.unwrap_or_else(|| path.to_owned());
    Some(markdown_data(
        "File excerpt",
        &[("Path", Some(shown))],
        &numbered.join("\n"),
    ))
}

/// The text for the end of a summary of `messages`. The approved plan is in it whatever the budget
/// is; the checklist and the files share `budget` tokens. `limit` is the size of the window.
pub(crate) async fn working_set_recovery(
    options: &CompactionOptions,
    messages: &[Message],
    budget: u64,
    limit: u64,
) -> String {
    let plan = carried_plan(options, messages, limit).await;
    let cap = budget.min(MAX_TOKENS);
    if cap < MIN_TOKENS {
        return plan;
    }
    let mut sections = Vec::new();
    let mut used = 0;
    if let Some(checklist) = latest_checklist(messages) {
        let block = format!("### Active Todo List\n\n{}", scrub(checklist, options));
        let cost = text_tokens(&block);
        if cost <= cap {
            sections.push(block);
            used += cost;
        }
    }
    let mut files = Vec::new();
    for path in options.tool_context.reads.recent_paths(MAX_FILES) {
        if cap - used < MIN_FILE_TOKENS {
            break;
        }
        let Some(block) = excerpt(&path, options).await else {
            continue;
        };
        let cost = text_tokens(&block);
        if used + cost <= cap {
            files.push(block);
            used += cost;
        }
    }
    if !files.is_empty() {
        sections.push(format!(
            "### Recently Active Files (Restored After Compaction)\n\n{}",
            files.join("\n\n")
        ));
    }
    if sections.is_empty() {
        return plan;
    }
    format!(
        "{plan}\n\n## Restored Working Set\n\n{}",
        sections.join("\n\n")
    )
}
