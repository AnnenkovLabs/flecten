//! Who wrote which line of a file, from the checkpoints of its project and what git knows.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::redact::redact;
use fl_base::strings::lossy;
use fl_base::{Result, task};
use fl_checkpoints::{CheckpointStore, ObjectStore, hash_bytes};
use fl_exec::sandbox::{GitOptions, SandboxManager, SandboxManagerOptions, must_git};
use fl_ports::{Checkpoint, CheckpointFile, Checkpoints};
use fl_text::{DiffHunk, DiffLineKind, DiffResult, diff_text};

/// One recorded change of one file.
pub(super) struct Edit {
    pub(super) checkpoint: Arc<Checkpoint>,
    pub(super) file: CheckpointFile,
    objects: Arc<ObjectStore>,
    /// Set when the change sits in the worktree of a chat.
    pub(super) branch: Option<String>,
}

/// Recorded changes of the project and of every worktree to the paths `matches` takes, newest first.
pub(super) async fn recorded_edits(
    project: &Path,
    matches: &(dyn Fn(&str) -> bool + Send + Sync),
) -> Result<Vec<Arc<Edit>>> {
    let options = SandboxManagerOptions {
        project: project.to_owned(),
        ..Default::default()
    };
    let sandboxes = SandboxManager::new(options).list().await;
    let mut folders = vec![(project.to_owned(), None)];
    folders.extend(
        sandboxes
            .into_iter()
            .map(|view| (PathBuf::from(view.record.path), Some(view.record.branch))),
    );
    let mut edits = Vec::new();
    for (cwd, branch) in folders {
        let store = CheckpointStore::new(&cwd, None);
        let objects = Arc::new(ObjectStore::new(store.root().join("objects")));
        for checkpoint in store.list().await? {
            let checkpoint = Arc::new(checkpoint);
            let open = checkpoint.finalized_at.is_none();
            let changed = checkpoint.files.iter().filter(|file| {
                matches(&file.path) && (open || file.before_hash != file.after_hash)
            });
            edits.extend(changed.map(|file| {
                Arc::new(Edit {
                    checkpoint: Arc::clone(&checkpoint),
                    file: file.clone(),
                    objects: Arc::clone(&objects),
                    branch: branch.clone(),
                })
            }));
        }
    }
    edits.sort_by(|a, b| b.checkpoint.created_at.cmp(&a.checkpoint.created_at));
    Ok(edits)
}

impl Edit {
    fn started(&self) -> &str {
        self.checkpoint
            .started_at
            .as_ref()
            .unwrap_or(&self.checkpoint.created_at)
    }

    /// Whether `other` changed the same file while the command behind this change ran.
    pub(super) fn overlaps(&self, other: &Self) -> bool {
        self.checkpoint.started_at.is_some()
            && other.file.path == self.file.path
            && other.branch == self.branch
            && other.started() <= self.checkpoint.created_at.as_str()
            && other.checkpoint.created_at.as_str() >= self.started()
    }

    /// The text behind a hash, empty for a file that was not there; nothing when it is binary.
    fn content(&self, hash: Option<&String>) -> Result<Option<String>> {
        let Some(hash) = hash.filter(|hash| !hash.is_empty()) else {
            return Ok(Some(String::new()));
        };
        let bytes = self.objects.read(hash)?;
        Ok((!bytes.contains(&0)).then(|| lossy(bytes)))
    }

    fn change(&self) -> Result<Option<DiffResult>> {
        let before = self.content(self.file.before_hash.as_ref())?;
        let after = self.content(self.file.after_hash.as_ref())?;
        Ok(before
            .zip(after)
            .map(|(before, after)| diff_text(&redact(&before), &redact(&after))))
    }
}

/// The redacted line diff of a change; nothing for binary, unfinished or pruned content.
pub(super) async fn change_of(edit: &Arc<Edit>) -> Option<DiffResult> {
    edit.checkpoint.finalized_at.as_ref()?;
    let edit = Arc::clone(edit);
    task::blocking("recorded change", Box::new(move || edit.change()))
        .await
        .ok()
        .flatten()
}

/// Why lines have no owner.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Unowned {
    Differs,
    Older,
    Large,
}

pub(super) struct Attributed {
    /// Current numbers of the lines each change wrote.
    pub(super) owned: Vec<(Arc<Edit>, Vec<u32>)>,
    pub(super) rest: Vec<u32>,
    pub(super) reason: Unowned,
}

/// Walks the recorded contents of one file backwards from what it holds now.
pub(super) async fn attribute_lines(
    current: Vec<u8>,
    lines: Vec<u32>,
    edits: Vec<Arc<Edit>>,
) -> Result<Attributed> {
    task::blocking(
        "line history",
        Box::new(move || Ok(attribute(current, &lines, &edits))),
    )
    .await
}

/// The change that left the content `hash`, no later than the change `before`.
fn writer<'a>(
    edits: &'a [Arc<Edit>],
    used: &HashSet<*const Edit>,
    hash: &str,
    before: Option<&str>,
) -> Option<&'a Arc<Edit>> {
    let candidates: Vec<&Arc<Edit>> = edits
        .iter()
        .filter(|edit| {
            !used.contains(&Arc::as_ptr(edit))
                && edit.checkpoint.finalized_at.is_some()
                && edit.file.after_hash.as_deref() == Some(hash)
                && before.is_none_or(|before| edit.checkpoint.created_at.as_str() <= before)
        })
        .collect();
    let own = candidates.iter().find(|edit| edit.branch.is_none());
    let found = *own.or_else(|| candidates.first())?;
    let Some(from) = &found.checkpoint.started_at else {
        return Some(found);
    };
    // The snapshot of a command also holds what a tool wrote meanwhile; the tool knows its own
    // words.
    let until = &found.checkpoint.created_at;
    let tool = candidates.iter().find(|edit| {
        let Checkpoint {
            command,
            created_at,
            ..
        } = &*edit.checkpoint;
        command.as_ref().is_none_or(String::is_empty) && created_at >= from && created_at <= until
    });
    Some(tool.copied().unwrap_or(found))
}

fn attribute(current: Vec<u8>, lines: &[u32], edits: &[Arc<Edit>]) -> Attributed {
    let mut owned: Vec<(Arc<Edit>, Vec<u32>)> = Vec::new();
    let mut used = HashSet::new();
    // The current number of a line and its number in `text`.
    let mut open: Vec<(u32, u32)> = lines.iter().map(|line| (*line, *line)).collect();
    let mut hash = hash_bytes(&current);
    let mut text = lossy(current);
    let mut before: Option<&str> = None;
    let mut reason = Unowned::Older;
    while !open.is_empty() {
        let Some(edit) = writer(edits, &used, &hash, before) else {
            if used.is_empty() {
                reason = Unowned::Differs;
            }
            break;
        };
        used.insert(Arc::as_ptr(edit));
        let Ok(Some(previous)) = edit.content(edit.file.before_hash.as_ref()) else {
            break;
        };
        let diff = diff_text(&previous, &text);
        if diff.hunks.is_empty() && diff.add + diff.del > 0 {
            reason = Unowned::Large;
            break;
        }
        let existed = edit.file.before_hash.is_some();
        let mut own = Vec::new();
        open.retain_mut(|(line, at)| {
            match line_before(&diff.hunks, *at).filter(|_| existed) {
                Some(old) => *at = old,
                None => own.push(*line),
            }
            own.last() != Some(line)
        });
        if !own.is_empty() {
            owned.push((Arc::clone(edit), own));
        }
        text = previous;
        hash = edit.file.before_hash.clone().unwrap_or_default();
        before = Some(&edit.checkpoint.created_at);
    }
    Attributed {
        owned,
        rest: open.into_iter().map(|(line, _)| line).collect(),
        reason,
    }
}

/// Where line `at` of the new text was before; nothing when the change wrote it.
fn line_before(hunks: &[DiffHunk], at: u32) -> Option<u32> {
    let mut shift = 0i64;
    for hunk in hunks {
        if let Some(here) = hunk.lines.iter().find(|line| line.new_line == Some(at)) {
            return here.old_line;
        }
        if hunk
            .lines
            .iter()
            .all(|line| line.new_line.is_none_or(|new| new < at))
        {
            for line in &hunk.lines {
                shift += match line.kind {
                    DiffLineKind::Del => 1,
                    DiffLineKind::Add => -1,
                    DiffLineKind::Ctx => 0,
                };
            }
        }
    }
    u32::try_from(i64::from(at) + shift).ok()
}

/// Line numbers as runs of neighbours.
pub(super) fn runs(lines: &[u32]) -> Vec<(u32, u32)> {
    let mut sorted = lines.to_vec();
    sorted.sort_unstable();
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for line in sorted {
        match runs.last_mut() {
            Some((_, last)) if line == *last + 1 => *last = line,
            _ => runs.push((line, line)),
        }
    }
    runs
}

const COMMIT: &str = "--format=%h by %an, %ad: %s";

/// Output of git; empty when it failed, as in a folder without a repository.
async fn git(cwd: &Path, args: &[&str]) -> String {
    let done = must_git(cwd, args, GitOptions::default()).await;
    done.map(|done| done.text()).unwrap_or_default()
}

fn commit_lines(log: &str) -> Vec<String> {
    log.lines()
        .filter(|line| !line.is_empty())
        .map(|line| redact(line).into_owned())
        .collect()
}

/// The newest commits that touched the file.
pub(super) async fn last_commits(cwd: &Path, path: &str) -> Vec<String> {
    let args = ["log", "-n", "3", COMMIT, "--date=iso-strict", "--", path];
    commit_lines(&git(cwd, &args).await)
}

/// The commits git names for these lines; lines that are not committed have none.
pub(super) async fn commits_of(cwd: &Path, path: &str, lines: &[u32]) -> Vec<String> {
    let ranges: Vec<String> = runs(lines)
        .iter()
        .map(|(from, to)| format!("-L{from},{to}"))
        .collect();
    let mut args = vec!["blame", "--line-porcelain"];
    args.extend(ranges.iter().map(String::as_str));
    args.extend(["--", path]);
    let blame = git(cwd, &args).await;
    let mut commits: Vec<&str> = Vec::new();
    let mut header = true;
    for line in blame.split('\n') {
        let commit = line.split(' ').next().unwrap_or_default();
        let real = commit.bytes().any(|byte| byte != b'0');
        if header && real && !commits.contains(&commit) {
            commits.push(commit);
        }
        header = line.starts_with('\t');
    }
    if commits.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["log", "--no-walk", COMMIT, "--date=iso-strict"];
    args.extend(commits);
    commit_lines(&git(cwd, &args).await)
}
