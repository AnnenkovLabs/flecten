//! Reads instruction files and their imports within one byte budget.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use fl_base::fs::read_start;
use fl_base::paths::canonical_path;
use fl_base::{strings, utf16};

const MAX_INSTRUCTION_BYTES: usize = 65_536;
const MAX_IMPORTS_PER_FILE: usize = 8;

pub(super) struct Budget {
    remaining: usize,
    /// Something was left out.
    pub limited: bool,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            remaining: MAX_INSTRUCTION_BYTES,
            limited: false,
        }
    }
}

/// The text of a regular file, or nothing when it is empty, missing or over the budget.
pub(super) fn read_text_file(
    path: &Path,
    budget: &mut Budget,
    allow_truncate: bool,
) -> Option<String> {
    if budget.remaining == 0 {
        budget.limited = true;
        return None;
    }
    if !path.is_file() {
        return None;
    }
    let (mut bytes, more) = read_start(path, budget.remaining as u64).ok()?;
    if more {
        budget.limited = true;
        if !allow_truncate {
            return None;
        }
        // A character that the cut splits is left out whole.
        if let Err(error) = std::str::from_utf8(&bytes)
            && error.error_len().is_none()
        {
            bytes.truncate(error.valid_up_to());
        }
    }
    let text = strings::lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if more {
        budget.remaining = 0;
        let kept = text.trim_end_matches(strings::is_space);
        return (!kept.is_empty()).then(|| {
            format!(
                "{kept}\n\n[Instruction file truncated at startup budget; use read on {} to inspect the rest.]",
                path.display()
            )
        });
    }
    let text = strings::trim(text);
    if text.is_empty() {
        return None;
    }
    budget.remaining = budget.remaining.saturating_sub(text.len());
    Some(text.to_owned())
}

/// The path of an `@file` line, when it stays below the folder of the file.
fn import_of(line: &str) -> Option<&str> {
    let line = strings::trim(line);
    let relative = line.strip_prefix('@')?;
    let inside = !relative.contains("..")
        && !relative.starts_with(['/', '~'])
        && Path::new(relative)
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    (utf16::len(line) >= 3 && !line.contains(' ') && inside).then_some(relative)
}

/// `text` with the files its `@file` lines name appended.
pub(super) fn expand_imports(
    base_file: &Path,
    text: String,
    seen: &mut HashSet<PathBuf>,
    budget: &mut Budget,
) -> String {
    let Some(folder) = base_file.parent() else {
        return text;
    };
    let mut extra = Vec::new();
    for line in text.split('\n') {
        if extra.len() >= MAX_IMPORTS_PER_FILE || budget.remaining == 0 {
            break;
        }
        let Some(relative) = import_of(line) else {
            continue;
        };
        let Ok(target) = canonical_path(&folder.join(relative)) else {
            continue;
        };
        if seen.contains(&target) {
            continue;
        }
        let Some(imported) = read_text_file(&target, budget, true) else {
            continue;
        };
        seen.insert(target);
        extra.push(format!("<!-- imported from {relative} -->\n{imported}"));
    }
    if extra.is_empty() {
        return text;
    }
    format!("{text}\n\n{}", extra.join("\n\n"))
}
