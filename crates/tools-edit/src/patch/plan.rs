//! Checks every file section against the disk before anything is written.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_ports::{ReadState, ToolContext};
use fl_text::{Hunk, PatchFile, PatchOp};
use fl_tool_util::{Encoding, display_path, link_target, mutation_path};

use super::commit::{Change, path_key};
use super::hunks::{ambiguous_hunk, apply_hunks};
use crate::support::{Original, knowledge};

/// What the result says about one file section.
pub(super) struct Summary {
    pub path: String,
    pub from: Option<String>,
    pub state: &'static str,
    pub before: String,
    pub after: String,
}

/// The new state of every file the patch touches.
#[derive(Default)]
pub(super) struct Plan {
    pub changes: Vec<Change>,
    pub summaries: Vec<Summary>,
}

async fn writable(context: &ToolContext, why: Option<&str>, name: &str) -> Result<PathBuf, String> {
    let path = mutation_path(&context.cwd, name, why, &context.authorized_external_paths)
        .map_err(|error| error.to_string())?;
    if let Some(sandbox) = context.current_boundary().sandbox {
        for path in [&path, &link_target(&path)] {
            let decision = sandbox.check_write(path).await;
            if !decision.allowed {
                return Err(decision.reason);
            }
        }
    }
    Ok(path)
}

fn existing(path: &Path, name: &str) -> Result<Option<Original>, String> {
    let cannot = |error: std::io::Error| format!("Cannot read {name}: {error}");
    let info = match std::fs::symlink_metadata(path) {
        Ok(info) => info,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(cannot(error)),
    };
    if info.is_dir() {
        return Err(format!("{name} is a directory"));
    }
    if !info.is_file() && !info.is_symlink() {
        return Err(format!("{name} is not a regular file"));
    }
    Original::read(path).map(Some).map_err(cannot)
}

/// The new text of a file. Its old lines prove that the model knows the place, so a file that it did
/// not read, or that changed since, only has to leave no doubt about which place is meant.
fn patched(name: &str, body: &str, hunks: &[Hunk], known: ReadState) -> Result<String, String> {
    if hunks.is_empty() {
        return Ok(body.to_owned());
    }
    let reason = match known {
        ReadState::Current => return apply_hunks(name, body, hunks),
        ReadState::Unread => "was not read in this session",
        ReadState::Changed => "changed after it was read",
    };
    let text =
        apply_hunks(name, body, hunks).map_err(|error| format!("{name} {reason}. {error}"))?;
    match ambiguous_hunk(body, hunks) {
        Some(number) => Err(format!(
            "{name} {reason}, and hunk {number} fits more than one place in it. Read the file and rebuild the patch, or add context lines that stand there only once."
        )),
        None => Ok(text),
    }
}

pub(super) async fn plan(
    files: &[PatchFile],
    why: Option<&str>,
    context: &ToolContext,
) -> Result<Plan, String> {
    context.signal.check().map_err(|error| error.to_string())?;
    let mut seen = HashSet::new();
    let mut paths = Vec::with_capacity(files.len());
    for file in files {
        let path = writable(context, why, &file.path).await?;
        // A link and its target are one file for a change of content.
        let real = match file.op {
            PatchOp::Update { move_to: None, .. } => link_target(&path),
            _ => path.clone(),
        };
        if !seen.insert(path_key(&real)) {
            return Err(format!("Patch changes {} more than once", file.path));
        }
        paths.push(path);
    }

    let mut plan = Plan::default();
    for (file, path) in files.iter().zip(paths) {
        let name = &file.path;
        let display = display_path(&context.cwd, &path);
        let found = existing(&path, name)?;
        match &file.op {
            PatchOp::Add { content } => {
                if found.is_some() {
                    return Err(format!("Add File: {name} already exists"));
                }
                let mut text = content.join("\n");
                if !content.is_empty() {
                    text.push('\n');
                }
                plan.summaries.push(Summary {
                    path: display.clone(),
                    from: None,
                    state: "A",
                    before: String::new(),
                    after: text.clone(),
                });
                plan.changes.push(Change {
                    target: path.clone(),
                    path,
                    previous: None,
                    content: Some(text),
                    encoding: Encoding::Utf8,
                    bom_bytes: 0,
                    mode: None,
                    known: true,
                });
            }
            PatchOp::Delete => {
                let original = found.ok_or_else(|| format!("Delete File: {name} not found"))?;
                // Nothing in the section shows that the model knows what it deletes.
                match knowledge(context, &path, name, &original).await? {
                    ReadState::Current => {}
                    ReadState::Unread => {
                        return Err(format!("Read {name} before deleting it via apply_patch."));
                    }
                    ReadState::Changed => {
                        return Err(format!(
                            "{name} changed after it was read. Read it again before deleting it."
                        ));
                    }
                }
                plan.summaries.push(Summary {
                    path: display.clone(),
                    from: None,
                    state: "D",
                    before: original.text.clone(),
                    after: String::new(),
                });
                plan.changes.push(Change::removal(path, original));
            }
            PatchOp::Update { move_to, hunks } => {
                let original = found.ok_or_else(|| format!("Update File: {name} not found"))?;
                let state = knowledge(context, &path, name, &original).await?;
                let known = state == ReadState::Current;
                if let Some(refusal) = original.refusal(name) {
                    return Err(refusal);
                }
                let bom = original.text.starts_with('\u{feff}');
                let body = original
                    .text
                    .strip_prefix('\u{feff}')
                    .unwrap_or(&original.text);
                let mut text = patched(name, body, hunks, state)?;
                if bom {
                    text.insert(0, '\u{feff}');
                }
                let Some(move_to) = move_to else {
                    plan.summaries.push(Summary {
                        path: display.clone(),
                        from: None,
                        state: "M",
                        before: original.text.clone(),
                        after: text.clone(),
                    });
                    plan.changes.push(Change {
                        target: link_target(&path),
                        path,
                        content: Some(text),
                        encoding: original.encoding,
                        bom_bytes: original.bom_bytes,
                        mode: original.mode,
                        known,
                        previous: Some(original),
                    });
                    continue;
                };
                let target = writable(context, why, move_to).await?;
                // A change of letter case alone, where both names are one file.
                let case_only = path_key(&target) == path_key(&path) && target != path;
                if !case_only && seen.contains(&path_key(&target)) {
                    return Err(format!("Patch moves to {move_to} more than once"));
                }
                seen.insert(path_key(&target));
                if !case_only && existing(&target, move_to)?.is_some() {
                    return Err(format!("Move to: {move_to} already exists"));
                }
                let target_display = display_path(&context.cwd, &target);
                plan.summaries.push(Summary {
                    path: target_display.clone(),
                    from: Some(display.clone()),
                    state: "R",
                    before: original.text.clone(),
                    after: text.clone(),
                });
                let moved = Change {
                    target: target.clone(),
                    path: target,
                    previous: None,
                    content: Some(text),
                    encoding: original.encoding,
                    bom_bytes: original.bom_bytes,
                    mode: original.mode,
                    known,
                };
                plan.changes.push(Change::removal(path, original));
                plan.changes.push(moved);
            }
        }
    }
    Ok(plan)
}
