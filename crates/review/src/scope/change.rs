//! Reads a change: its files, size, commit messages and project rules.

use std::collections::HashSet;
use std::path::Path;

use fl_base::strings::{locale_compare, trim};
use fl_base::{Abort, Error, Result, utf16};
use fl_proto_services::review_run::{ReviewNote, ReviewNoteCode, ReviewSkipReason, ReviewSkipped};

use super::diff::parse_unified_diff;
use super::filters::{MAX_REVIEW_FILES, classify_file_skip, classify_path_skip, is_file_too_large};
use super::refs::{ChangeRange, is_empty_tree};
use super::source::content_skip;
use super::{DiffStatus, GitOptions, ScopeFile, git, git_line, skipped};
use crate::text::split_lines;

// Paths stay readable, and the person's git settings cannot run a program or rename the sides.
const QUOTE_OFF: [&str; 2] = ["-c", "core.quotePath=false"];
const DIFF_OPTIONS: [&str; 7] = [
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "-M",
    "--relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];
const INLINE_PATCH_CHARS: usize = 24_000;
const UNTRACKED_LIMIT: usize = MAX_REVIEW_FILES * 2;
const INTENT_BYTES: usize = 16 * 1024;

#[derive(Default)]
pub(super) struct ChangeRead {
    pub files: Vec<ScopeFile>,
    pub deleted: Vec<ScopeFile>,
    pub skipped: Vec<ReviewSkipped>,
    pub notes: Vec<ReviewNote>,
}

/// The size of a change.
#[derive(Debug, Default)]
pub(crate) struct ChangeStats {
    pub files: u64,
    pub additions: u64,
    pub deletions: u64,
}

fn options(signal: &Abort, max_bytes: Option<usize>) -> GitOptions {
    GitOptions {
        signal: signal.clone(),
        max_bytes,
        attributes: None,
    }
}

/// The attributes come from the base: a change must not mark its own code as binary to hide it.
fn diff_options(range: &ChangeRange, signal: &Abort) -> GitOptions {
    GitOptions {
        attributes: Some(range.base.clone()),
        ..options(signal, None)
    }
}

fn diff_args<'a>(extra: &[&'a str], range: &'a ChangeRange) -> Vec<&'a str> {
    let mut args = QUOTE_OFF.to_vec();
    args.push("diff");
    args.extend_from_slice(extra);
    args.extend(DIFF_OPTIONS);
    args.push(&range.base);
    args.extend(range.head.as_deref());
    args.push("--");
    args
}

/// The paths of a `-z` listing, or git's words about why there is none.
async fn listed(
    cwd: &Path,
    args: &[&str],
    signal: &Abort,
) -> std::result::Result<Vec<String>, String> {
    let listed = git(cwd, args, &options(signal, None)).await;
    if !listed.ok {
        return Err(listed.stderr);
    }
    Ok(listed
        .stdout
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}

async fn list_untracked(cwd: &Path, signal: &Abort) -> std::result::Result<Vec<String>, String> {
    let args = ["ls-files", "--others", "--exclude-standard", "-z"];
    listed(cwd, &args, signal).await
}

fn added_patch(path: &str, lines: &[String]) -> String {
    let mut patch = format!(
        "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@",
        lines.len()
    );
    for line in lines {
        patch.push_str("\n+");
        patch.push_str(line);
    }
    patch
}

/// An untracked file as an added file of the change, or the reason it is left out.
async fn untracked_file(
    cwd: &Path,
    path: &str,
) -> std::result::Result<ScopeFile, ReviewSkipReason> {
    let full = cwd.join(path);
    if let Some(reason) = classify_path_skip(path) {
        return Err(reason);
    }
    // As git shows it, a link is the path it holds; the file behind it can be anywhere.
    let bytes = match tokio::fs::read_link(&full).await {
        Ok(target) => target.to_string_lossy().into_owned().into_bytes(),
        Err(_) => {
            if let Some(reason) = is_file_too_large(&full).await {
                return Err(reason);
            }
            let read = tokio::fs::read(&full).await;
            read.map_err(|_| ReviewSkipReason::Missing)?
        }
    };
    if bytes.contains(&0) {
        return Err(ReviewSkipReason::Binary);
    }
    let text = fl_base::strings::lossy(bytes);
    let lines = split_lines(&text);
    let count = lines.len() as u64;
    Ok(ScopeFile {
        path: path.to_owned(),
        old_path: None,
        status: DiffStatus::Added,
        additions: count,
        deletions: 0,
        changed: Some(if count > 0 {
            vec![(1, count)]
        } else {
            Vec::new()
        }),
        patch: (utf16::len(&text) <= INLINE_PATCH_CHARS).then(|| added_patch(path, &lines)),
    })
}

/// Tracked files from `git diff`, and untracked ones when the range ends at the working tree.
/// `paths` narrows both.
pub(super) async fn read_change(
    cwd: &Path,
    range: &ChangeRange,
    paths: Option<&[String]>,
    signal: &Abort,
) -> Result<ChangeRead> {
    let mut args = diff_args(&["-U3"], range);
    args.extend(paths.unwrap_or_default().iter().map(String::as_str));
    let diff = git(cwd, &args, &diff_options(range, signal)).await;
    if !diff.ok {
        let message = if diff.stderr.is_empty() {
            "Git could not read this change."
        } else {
            &diff.stderr
        };
        return Err(Error::invalid(message));
    }
    let mut read = ChangeRead::default();
    if diff.truncated {
        read.notes.push(ReviewNote {
            code: ReviewNoteCode::DiffTruncated,
            detail: None,
        });
    }
    let mut seen = HashSet::new();
    for (file, binary) in parse_unified_diff(&diff.stdout) {
        seen.insert(file.path.clone());
        if file.status == DiffStatus::Deleted {
            read.deleted.push(file);
            continue;
        }
        let mut skip = if binary {
            Some(ReviewSkipReason::Binary)
        } else {
            classify_file_skip(&file.path)
        };
        if skip.is_none() {
            skip = content_skip(cwd, range.head.as_deref(), &file.path, signal).await;
        }
        match skip {
            Some(reason) => read.skipped.push(skipped(file.path, reason)),
            None => read.files.push(file),
        }
    }
    if range.untracked {
        let wanted: Option<HashSet<&String>> = paths.map(|paths| paths.iter().collect());
        let untracked = list_untracked(cwd, signal)
            .await
            .map_err(Error::invalid)?
            .into_iter()
            .filter(|path| {
                !seen.contains(path) && wanted.as_ref().is_none_or(|w| w.contains(path))
            });
        for path in untracked.take(UNTRACKED_LIMIT) {
            match untracked_file(cwd, &path).await {
                Ok(file) => read.files.push(file),
                Err(reason) => read.skipped.push(skipped(path, reason)),
            }
        }
    }
    read.files.sort_by(|a, b| locale_compare(&a.path, &b.path));
    if read.files.len() > MAX_REVIEW_FILES {
        let detail = Some(format!("{} > {MAX_REVIEW_FILES}", read.files.len()));
        read.notes.push(ReviewNote {
            code: ReviewNoteCode::FilesCapped,
            detail,
        });
        read.files.truncate(MAX_REVIEW_FILES);
    }
    Ok(read)
}

/// The size of a change without reading its patches.
pub(crate) async fn change_stats(
    cwd: &Path,
    range: &ChangeRange,
    signal: &Abort,
) -> std::result::Result<ChangeStats, String> {
    let mut stats = ChangeStats::default();
    let args = diff_args(&["--numstat"], range);
    let listed = git(cwd, &args, &diff_options(range, signal)).await;
    if !listed.ok {
        return Err(listed.stderr);
    }
    for line in listed.stdout.split('\n') {
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() < 3 {
            continue;
        }
        stats.files += 1;
        // A binary file reports "-" for both counts.
        stats.additions += cells[0].parse().unwrap_or(0);
        stats.deletions += cells[1].parse().unwrap_or(0);
    }
    if range.untracked {
        let untracked = list_untracked(cwd, signal).await?;
        let read = untracked
            .iter()
            .filter(|p| classify_path_skip(p).is_none())
            .count();
        stats.files += read as u64;
    }
    Ok(stats)
}

/// Changed files of the repository that lie outside the folder that is open. Nothing is read of
/// them: the person is told they are there.
pub(super) async fn outside_changes(cwd: &Path, range: &ChangeRange, signal: &Abort) -> usize {
    let prefix = ["rev-parse", "--show-prefix"];
    let Some(prefix) = git_line(cwd, &prefix, signal).await else {
        return 0;
    };
    let top = ["rev-parse", "--show-toplevel"];
    let Some(top) = git_line(cwd, &top, signal).await else {
        return 0;
    };
    let top = Path::new(&top);
    let mut args = vec![
        "diff",
        "--name-only",
        "--no-ext-diff",
        "--no-relative",
        "-z",
    ];
    args.push(&range.base);
    args.extend(range.head.as_deref());
    args.push("--");
    let mut changed = listed(top, &args, signal).await.unwrap_or_default();
    if range.untracked {
        changed.extend(list_untracked(top, signal).await.unwrap_or_default());
    }
    changed
        .iter()
        .filter(|path| !path.starts_with(&prefix))
        .count()
}

/// Commit subjects and bodies of the range, newest first. Untrusted text.
pub(super) async fn change_intent(cwd: &Path, range: &ChangeRange, signal: &Abort) -> String {
    let head = range.head.as_deref().unwrap_or("HEAD");
    let commits = if is_empty_tree(&range.base) {
        head.to_owned()
    } else {
        format!("{}..{head}", range.base)
    };
    let args = [
        "log",
        "--no-color",
        "--pretty=format:%s%n%b",
        "-n",
        "20",
        &commits,
    ];
    let log = git(cwd, &args, &options(signal, Some(INTENT_BYTES))).await;
    if log.ok {
        trim(&log.stdout).to_owned()
    } else {
        String::new()
    }
}

/// Files of a committed range that the working tree has changed again since.
pub(super) async fn dirty_overlap(
    cwd: &Path,
    range: &ChangeRange,
    files: &[ScopeFile],
    signal: &Abort,
) -> usize {
    let Some(head) = range.head.as_deref().filter(|_| !files.is_empty()) else {
        return 0;
    };
    let mut args = QUOTE_OFF.to_vec();
    args.extend([
        "diff",
        "--name-only",
        "--no-ext-diff",
        "--relative",
        "-z",
        head,
        "--",
    ]);
    let listed = git(cwd, &args, &options(signal, None)).await;
    if !listed.ok {
        return 0;
    }
    let dirty: HashSet<&str> = listed.stdout.split('\0').collect();
    files
        .iter()
        .filter(|file| dirty.contains(file.path.as_str()))
        .count()
}
