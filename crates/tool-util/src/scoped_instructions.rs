//! Instructions of subfolders and path-scoped rules, told when a file below them is first touched.

use std::fs;
use std::path::Path;

use fl_base::paths::{canonical_path, resolve};
use fl_base::strings::trim;
use fl_context::parse_rule_frontmatter;
use globset::GlobBuilder;

use crate::paths::{display_path, is_inside};

const INSTRUCTION_NAMES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];
const RULE_DIRS: [&str; 2] = [".flecten/rules", ".claude/rules"];
const MAX_RULE_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedInstructionNotice {
    pub path: String,
    pub text: String,
}

fn read_bounded(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let (bytes, truncated) = fl_base::fs::read_start(path, MAX_RULE_BYTES).ok()?;
    let decoded = String::from_utf8_lossy(&bytes);
    let text = trim(&decoded);
    if text.is_empty() {
        return None;
    }
    Some(if truncated {
        format!(
            "{text}\n\n[Truncated at {MAX_RULE_BYTES} bytes; use read on {} to inspect the rest]",
            path.display()
        )
    } else {
        text.to_owned()
    })
}

fn matches(pattern: &str, path: &str) -> bool {
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .backslash_escape(true)
        .build()
        .is_ok_and(|glob| glob.compile_matcher().is_match(path))
}

/// Finds the `AGENTS.md` and `CLAUDE.md` of the folders between `cwd` and the file (not of `cwd`,
/// which loads at startup) and the rules whose globs match it. `mark_seen` gets the real path of
/// each and answers whether it is new.
pub fn discover_scoped_instructions_for_file(
    cwd: &Path,
    file: &Path,
    mark_seen: &dyn Fn(&str) -> bool,
) -> Vec<ScopedInstructionNotice> {
    let mut notices = Vec::new();
    if !is_inside(cwd, file, &[]) {
        return notices;
    }
    let (Ok(root), Some(parent)) = (canonical_path(cwd), file.parent()) else {
        return notices;
    };
    let Ok(start) = canonical_path(parent) else {
        return notices;
    };
    let relative = display_path(cwd, file).replace('\\', "/");
    let mut tell = |path: &Path, text: String| {
        if mark_seen(&path.to_string_lossy()) {
            notices.push(ScopedInstructionNotice {
                path: display_path(cwd, path),
                text,
            });
        }
    };

    let mut dirs: Vec<&Path> = start
        .ancestors()
        .take(16)
        .take_while(|dir| *dir != root && is_inside(&root, dir, &[]))
        .collect();
    dirs.reverse();
    for dir in dirs {
        for name in INSTRUCTION_NAMES {
            if let Ok(candidate) = canonical_path(&dir.join(name))
                && let Some(text) = read_bounded(&candidate)
            {
                tell(&candidate, text);
            }
        }
    }

    for rule_dir in RULE_DIRS {
        let rule_dir = resolve(&cwd.join(rule_dir));
        let Ok(entries) = fs::read_dir(&rule_dir) else {
            continue;
        };
        let mut names: Vec<_> = entries
            .filter_map(|entry| Some(entry.ok()?.file_name()))
            .filter(|name| name.to_string_lossy().ends_with(".md"))
            .collect();
        names.sort();
        for name in names {
            let Ok(candidate) = canonical_path(&rule_dir.join(name)) else {
                continue;
            };
            let Some(raw) = read_bounded(&candidate) else {
                continue;
            };
            let rule = parse_rule_frontmatter(&raw);
            if !rule.body.is_empty() && rule.paths.iter().any(|pattern| matches(pattern, &relative))
            {
                tell(&candidate, rule.body);
            }
        }
    }
    notices
}
