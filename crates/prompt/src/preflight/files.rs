//! Which files to show: the named ones first, then the ones whose path holds the words of the task.

use std::path::Path;
use std::time::Instant;

use fl_base::strings::locale_compare;

use super::signals::{SOURCE_EXTS, Signals};
use crate::scan::{Scan, source_files};

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "dist",
    "build",
    "out",
    "coverage",
    "vendor",
    "target",
    "__pycache__",
    ".venv",
    "venv",
    ".next",
    ".cache",
    ".flecten",
    ".flecten-scratch",
    ".agents",
];

fn score(relative: &str, terms: &[String]) -> u64 {
    let lower = relative.to_lowercase();
    let matched = terms
        .iter()
        .filter(|term| lower.contains(term.as_str()))
        .count() as u64;
    let source = ["src/", "lib/", "app/"]
        .iter()
        .any(|root| lower.starts_with(root));
    matched * 4 + u64::from(source)
}

/// Paths below `cwd` with `/`, best first.
pub(super) fn candidates(
    cwd: &Path,
    signals: &Signals,
    max_files: usize,
    deadline: Instant,
) -> Vec<String> {
    let root = fl_base::paths::resolve(cwd);
    let mut ordered: Vec<String> = Vec::new();
    for mentioned in &signals.paths {
        let path = fl_base::paths::resolve_from(&root, Path::new(mentioned));
        let Ok(relative) = path.strip_prefix(&root) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        if !relative.is_empty() && !ordered.contains(&relative) {
            ordered.push(relative);
        }
    }
    if ordered.len() >= max_files || signals.terms.is_empty() {
        return ordered;
    }
    let found = source_files(
        cwd,
        &Scan {
            deadline,
            max_entries: 600,
            max_depth: 5,
            batch: 1,
            skip: SKIP_DIRS,
            extensions: SOURCE_EXTS,
        },
    );
    let mut scored: Vec<(u64, String)> = found
        .into_iter()
        .map(|relative| (score(&relative, &signals.terms), relative))
        .filter(|(score, _)| *score >= 4)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| locale_compare(&a.1, &b.1)));
    for (_, relative) in scored {
        if ordered.len() >= max_files {
            break;
        }
        if !ordered.contains(&relative) {
            ordered.push(relative);
        }
    }
    ordered
}
