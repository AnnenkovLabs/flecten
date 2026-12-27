//! What a sandbox holds that its base does not.

use fl_base::{BoxFuture, Result};
use serde::{Deserialize, Serialize};

use super::git::{GitOptions, must_git};
use super::worktree::Worktree;
use super::written::written_ignored;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeStatus {
    /// Paths with uncommitted changes, new files included.
    pub dirty: u64,
    /// Commits after the base, on the branch of the worktree and on what is checked out now.
    pub commits: u64,
    /// Tracked files that differ from the base, committed or not.
    pub files: u64,
    pub insertions: u64,
    pub deletions: u64,
    /// Files the agent wrote with its file tools that git ignores: they are only in the folder.
    #[serde(default)]
    pub ignored: u64,
}

/// Its own branch, which `HEAD` can have left, and the base to leave out. The branch can be gone.
fn range(tree: &Worktree) -> [String; 2] {
    [
        format!("refs/heads/{}", tree.branch),
        format!("^{}", tree.base),
    ]
}

pub fn worktree_status(tree: &Worktree) -> BoxFuture<'_, Result<WorktreeStatus>> {
    Box::pin(async move {
        let [branch, before] = range(tree);
        let status = ["status", "--porcelain=v1", "-z", "--untracked-files=all"];
        let ahead = [
            "rev-list",
            "--count",
            "--ignore-missing",
            "HEAD",
            &branch,
            &before,
        ];
        let changes = ["diff", "--numstat", "-z", tree.base.as_str()];
        let (status, ahead, changes) = tokio::try_join!(
            must_git(&tree.path, &status, GitOptions::default()),
            must_git(&tree.path, &ahead, GitOptions::default()),
            must_git(&tree.path, &changes, GitOptions::default()),
        )?;
        Ok(WorktreeStatus {
            ignored: written_ignored(&tree.path).await?.len() as u64,
            dirty: count_status_entries(&status.text()),
            commits: ahead.text().trim().parse().unwrap_or(0),
            ..sum_numstat(&changes.text())
        })
    })
}

fn count_status_entries(listing: &str) -> u64 {
    let mut fields = listing.split('\0');
    let mut count = 0;
    while let Some(entry) = fields.next() {
        if entry.len() < 4 {
            continue;
        }
        count += 1;
        // A rename or a copy has the path it came from in the next field.
        if entry.starts_with(['R', 'C']) {
            fields.next();
        }
    }
    count
}

fn sum_numstat(listing: &str) -> WorktreeStatus {
    let mut sum = WorktreeStatus::default();
    let mut fields = listing.split('\0');
    while let Some(field) = fields.next() {
        let mut parts = field.splitn(3, '\t');
        let (Some(insertions), Some(deletions), Some(path)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        sum.files += 1;
        // Binary files have "-" for both.
        sum.insertions += insertions.parse().unwrap_or(0);
        sum.deletions += deletions.parse().unwrap_or(0);
        if path.is_empty() {
            // A rename has its two paths in the next fields.
            fields.nth(1);
        }
    }
    sum
}

/// The work that exists only in the sandbox, as lines for a person.
pub fn describe_work(tree: &Worktree) -> BoxFuture<'_, Result<String>> {
    Box::pin(async move {
        let [branch, before] = range(tree);
        let status = ["status", "--porcelain=v1", "--untracked-files=all"];
        let log = [
            "log",
            "--oneline",
            "--no-decorate",
            "--ignore-missing",
            "HEAD",
            &branch,
            &before,
        ];
        let (status, log) = tokio::try_join!(
            must_git(&tree.path, &status, GitOptions::default()),
            must_git(&tree.path, &log, GitOptions::default()),
        )?;
        let mut lines = section("Changed files:", &status.text());
        let ignored = written_ignored(&tree.path).await?.join("\n");
        lines.extend(section("Files git ignores, written here:", &ignored));
        lines.extend(section("Unmerged commits:", &log.text()));
        Ok(lines.join("\n"))
    })
}

fn section(title: &str, listing: &str) -> Vec<String> {
    const MAX_LINES: usize = 50;
    let entries: Vec<&str> = listing
        .split('\n')
        .filter(|line| !line.is_empty())
        .collect();
    if entries.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![title.to_owned()];
    lines.extend(
        entries
            .iter()
            .take(MAX_LINES)
            .map(|line| format!("- {line}")),
    );
    if entries.len() > MAX_LINES {
        lines.push(format!("- and {} more", entries.len() - MAX_LINES));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_is_one_entry() {
        let listing = " M a.ts\0R  new.ts\0old.ts\0?? b c.ts\0";
        assert_eq!(count_status_entries(listing), 3);
        assert_eq!(count_status_entries(""), 0);
        let changes = "3\t1\ta.ts\0-\t-\tlogo.png\x002\t0\t\0old.ts\0new.ts\x004\t4\tb\tc\0";
        assert_eq!(
            sum_numstat(changes),
            WorktreeStatus {
                files: 4,
                insertions: 9,
                deletions: 5,
                ..WorktreeStatus::default()
            }
        );
    }

    #[test]
    fn a_long_section_counts_the_rest() {
        assert!(section("T", "").is_empty());
        let listing = "x\n".repeat(52);
        let lines = section("T", &listing);
        assert_eq!(lines.len(), 52);
        assert_eq!(lines[..2], ["T", "- x"]);
        assert_eq!(lines[51], "- and 2 more");
    }
}
