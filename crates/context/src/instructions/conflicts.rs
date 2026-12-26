//! Headings that two sources fill differently.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use fl_base::strings;

use super::InstructionSource;

/// One heading with two different bodies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstructionConflict {
    pub heading: String,
    pub paths: [PathBuf; 2],
}

fn trim_start(line: &str) -> &str {
    line.trim_start_matches(strings::is_space)
}

fn heading_of(line: &str) -> Option<&str> {
    let marked = trim_start(line).strip_prefix('#')?;
    let heading = strings::trim(marked.trim_start_matches('#'));
    (!heading.is_empty()).then_some(heading)
}

/// Headings with their bodies on one line each; `#` inside a code block is no heading.
fn sections(text: &str) -> Vec<(&str, String)> {
    let mut sections: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut fenced = false;
    for line in text.split('\n') {
        if trim_start(line).starts_with("```") {
            fenced = !fenced;
        } else if let Some(heading) = heading_of(line).filter(|_| !fenced) {
            sections.push((heading, Vec::new()));
            continue;
        }
        if let Some((_, body)) = sections.last_mut() {
            body.push(line);
        }
    }
    sections
        .into_iter()
        .map(|(heading, body)| (heading, strings::one_line(&body.join("\n"))))
        .collect()
}

pub(super) fn conflicts_of(sources: &[InstructionSource]) -> Vec<InstructionConflict> {
    let mut first: HashMap<&str, (&Path, String)> = HashMap::new();
    let mut reported = HashSet::new();
    let mut conflicts = Vec::new();
    for source in sources {
        for (heading, body) in sections(&source.text) {
            let Some((path, known)) = first.get(heading) else {
                first.insert(heading, (&source.path, body));
                continue;
            };
            if *path == source.path || *known == body || !reported.insert(heading) {
                continue;
            }
            conflicts.push(InstructionConflict {
                heading: heading.to_owned(),
                paths: [path.to_path_buf(), source.path.clone()],
            });
        }
    }
    conflicts
}
