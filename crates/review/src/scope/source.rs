//! Reads a file as the reviewed revision has it: from the working tree, or from git objects.

use std::path::Path;

use fl_base::Abort;
use fl_base::strings::trim;
use fl_base::utf16;
use fl_proto_services::review_run::ReviewSkipReason;

use super::filters::{MAX_FILE_BYTES, is_file_too_large};
use super::refs::is_empty_tree;
use super::{GitOptions, git};

const RULES: [&str; 3] = ["REVIEW.md", "AGENTS.md", "CLAUDE.md"];
const RULES_BYTES: usize = 64 * 1024;
/// Links followed from one rules file before it is given up as a loop.
const LINKS: usize = 5;

async fn shown(cwd: &Path, args: &[&str], signal: &Abort) -> Option<String> {
    let options = GitOptions {
        signal: signal.clone(),
        max_bytes: None,
        attributes: None,
    };
    let result = git(cwd, args, &options).await;
    result.ok.then_some(result.stdout)
}

/// The text of a file of `revision`, or of the working tree without one.
pub(crate) async fn read_source(
    cwd: &Path,
    revision: Option<&str>,
    path: &str,
    signal: &Abort,
) -> Option<String> {
    match revision {
        Some(revision) => {
            let spec = format!("{revision}:./{path}");
            shown(cwd, &["show", &spec], signal).await
        }
        None => {
            let bytes = tokio::fs::read(cwd.join(path)).await.ok()?;
            Some(fl_base::strings::lossy(bytes))
        }
    }
}

/// Why the content of a changed file is not read, judged where the change ends.
pub(super) async fn content_skip(
    cwd: &Path,
    head: Option<&str>,
    path: &str,
    signal: &Abort,
) -> Option<ReviewSkipReason> {
    let Some(head) = head else {
        return is_file_too_large(&cwd.join(path)).await;
    };
    let listed = shown(cwd, &["ls-tree", "-l", head, "--", path], signal).await;
    // `<mode> <type> <object> <size>\t<path>`
    let entry = listed.unwrap_or_default();
    let mut fields = entry.split_whitespace().skip(1);
    match (fields.next(), fields.nth(1)) {
        (Some("commit"), _) => Some(ReviewSkipReason::Submodule),
        (Some("blob"), Some(size)) => size
            .parse::<u64>()
            .ok()
            .filter(|size| *size > MAX_FILE_BYTES)
            .map(|_| ReviewSkipReason::Large),
        _ => Some(ReviewSkipReason::Missing),
    }
}

/// The rules of `base`; a link there is followed inside the revision.
async fn base_rules(cwd: &Path, base: &str, name: &str, signal: &Abort) -> Option<String> {
    let mut path = name.to_owned();
    for _ in 0..LINKS {
        let entry = shown(cwd, &["ls-tree", base, "--", &path], signal).await?;
        let text = read_source(cwd, Some(base), &path, signal).await?;
        if !entry.starts_with("120000 ") {
            return Some(text);
        }
        path = match path.rsplit_once('/') {
            Some((folder, _)) => format!("{folder}/{text}"),
            None => text,
        };
        path = resolved(&path)?;
    }
    None
}

/// A relative path without `.` and `..`, or nothing when it leaves the project.
fn resolved(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    (!path.starts_with('/')).then(|| parts.join("/"))
}

/// The rules files at the root. For a change they come from its base alone: neither a new nor an
/// edited one may tell the reviewers how to judge it.
pub(super) async fn project_rules(cwd: &Path, base: Option<&str>, signal: &Abort) -> String {
    let mut found: Vec<String> = Vec::new();
    for name in RULES {
        let text = match base {
            Some(base) if is_empty_tree(base) => None,
            Some(base) => base_rules(cwd, base, name, signal).await,
            None => read_source(cwd, None, name, signal).await,
        };
        let text = text.unwrap_or_default();
        let text = utf16::head(trim(&text), RULES_BYTES).to_owned();
        // CLAUDE.md is often a link to AGENTS.md.
        if !text.is_empty() && !found.contains(&text) {
            found.push(text);
        }
    }
    found.join("\n\n")
}
