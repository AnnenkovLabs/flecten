//! The paths and words of a task that point at files.

use crate::scan::extension;

pub(super) const SOURCE_EXTS: &[&str] = &[
    "ts", "tsx", "mts", "js", "jsx", "mjs", "py", "rs", "go", "java", "c", "h", "cpp", "hpp",
    "svelte", "json", "toml", "yaml", "yml",
];
const STOPWORDS: &[&str] = &[
    "the", "and", "for", "that", "this", "with", "from", "into", "make", "fix", "add", "update",
    "change", "check", "run", "file", "files", "code", "error", "bug", "issue", "task", "when",
    "should", "must", "not", "all", "are", "has", "have", "use",
];

/// Paths the task names and words that may stand in file names, both in order of appearance.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Signals {
    pub paths: Vec<String>,
    pub terms: Vec<String>,
}

fn add(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|known| known == value) {
        list.push(value.to_owned());
    }
}

pub(super) fn extract(prompt: &str) -> Signals {
    let mut signals = Signals::default();
    let runs = prompt.split(|c: char| !(c.is_ascii_alphanumeric() || "_-./".contains(c)));
    for run in runs {
        // A leading "./" says "here"; a dot folder or an absolute path keeps its start, and the dot
        // that ends a sentence is not part of a name.
        let mut raw = run.trim_end_matches('.');
        while let Some(rest) = raw.strip_prefix("./") {
            raw = rest;
        }
        if raw.len() < 3 {
            continue;
        }
        let source = extension(raw).is_some_and(|ext| SOURCE_EXTS.contains(&ext.as_str()));
        if raw.contains('/') || source {
            add(&mut signals.paths, raw);
        }
        for part in raw.split('/') {
            let stem = match part.rfind('.') {
                Some(dot) if dot > 0 => &part[..dot],
                _ => part,
            };
            let lower = stem.to_ascii_lowercase();
            let pieces = std::iter::once(lower.as_str())
                .chain(lower.split('_'))
                .chain(lower.split('-'));
            for piece in pieces {
                if piece.len() >= 3 && !STOPWORDS.contains(&piece) {
                    add(&mut signals.terms, piece);
                }
            }
        }
    }
    signals.paths.truncate(8);
    signals.terms.truncate(24);
    signals
}
