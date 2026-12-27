//! Turns presets and typed revision names into a range git understands.

use std::path::Path;

use fl_base::{Abort, Error, Result};
use fl_proto_services::review::ReviewPresetKind;
use fl_proto_services::review_run::ReviewPresetIssue;

use super::{GitOptions, git, git_line};

// The tree every repository has, named by its object format. A diff against it shows every file
// as added.
const EMPTY_TREE_SHA1: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const EMPTY_TREE_SHA256: &str = "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321";

pub(super) fn is_empty_tree(rev: &str) -> bool {
    rev == EMPTY_TREE_SHA1 || rev == EMPTY_TREE_SHA256
}

async fn empty_tree(cwd: &Path, signal: &Abort) -> String {
    let format = git_line(cwd, &["rev-parse", "--show-object-format"], signal).await;
    let tree = match format.as_deref() {
        Some("sha256") => EMPTY_TREE_SHA256,
        _ => EMPTY_TREE_SHA1,
    };
    tree.to_owned()
}

/// A shallow clone has no parent for its oldest commit, which would read as a project that is all
/// new.
async fn cut_by_clone(cwd: &Path, signal: &Abort) -> bool {
    let args = ["rev-parse", "--is-shallow-repository"];
    git_line(cwd, &args, signal).await.as_deref() == Some("true")
}

const TAG_PREFIXES: [&str; 6] = [
    "release-", "release_", "release", "version-", "version", "v",
];
const TAGS_SCANNED: usize = 20;

/// A change resolved to revisions.
#[derive(Debug, Clone, Default)]
pub(crate) struct ChangeRange {
    /// Where the diff starts: a commit or the empty tree.
    pub base: String,
    /// Where it ends; `None` for the working tree.
    pub head: Option<String>,
    /// The upstream, default branch, release tag or commit subject.
    pub detail: Option<String>,
    /// Untracked files are part of the change.
    pub untracked: bool,
    pub commits: Option<u64>,
}

/// A preset that cannot be started, with what explains it.
#[derive(Debug)]
pub(crate) struct Unavailable {
    pub issue: ReviewPresetIssue,
    pub detail: Option<String>,
}

fn unavailable(issue: ReviewPresetIssue) -> Unavailable {
    Unavailable {
        issue,
        detail: None,
    }
}

/// `v1.2.3`, `release-2.0`: numbers and dots only. Any suffix marks a pre-release.
pub fn is_release_tag(tag: &str) -> bool {
    let lower = fl_base::strings::trim(tag).to_lowercase();
    let mut name = lower.rsplit(['/', '@']).next().unwrap_or(&lower);
    if let Some(rest) = TAG_PREFIXES
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
    {
        name = rest;
    }
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() <= 4
        && parts
            .iter()
            .all(|p| (1..=10).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// A leading dash would be read by git as an option.
pub fn safe_ref(name: &str) -> bool {
    (1..=200).contains(&fl_base::utf16::len(name))
        && !name.starts_with('-')
        && name.chars().all(|c| c > ' ' && c != '\u{7f}')
}

pub(crate) async fn is_git_repo(cwd: &Path, signal: &Abort) -> bool {
    git_line(cwd, &["rev-parse", "--is-inside-work-tree"], signal)
        .await
        .as_deref()
        == Some("true")
}

/// Git's own words when the folder belongs to a repository and git will not work with it.
pub(crate) async fn repository_refusal(cwd: &Path, signal: &Abort) -> Option<String> {
    if !cwd.ancestors().any(|folder| folder.join(".git").exists()) {
        return None;
    }
    let options = GitOptions {
        signal: signal.clone(),
        max_bytes: None,
        attributes: None,
    };
    let inside = git(cwd, &["rev-parse", "--is-inside-work-tree"], &options).await;
    (!inside.ok).then_some(inside.stderr)
}

/// The full commit a revision names.
pub(super) async fn commit_of(cwd: &Path, name: &str, signal: &Abort) -> Option<String> {
    let spec = format!("{name}^{{commit}}");
    git_line(cwd, &["rev-parse", "--verify", "--quiet", &spec], signal).await
}

/// A short name of a revision for people; the empty tree has none.
pub(super) async fn short_revision(
    cwd: &Path,
    rev: Option<&str>,
    signal: &Abort,
) -> Option<String> {
    let rev = rev.filter(|rev| !is_empty_tree(rev))?;
    let short = git_line(cwd, &["rev-parse", "--short", rev], signal).await;
    Some(short.unwrap_or_else(|| rev.chars().take(8).collect()))
}

async fn count_commits(cwd: &Path, base: &str, head: &str, signal: &Abort) -> Option<u64> {
    let span = if is_empty_tree(base) {
        head.to_owned()
    } else {
        format!("{base}..{head}")
    };
    git_line(cwd, &["rev-list", "--count", &span], signal)
        .await?
        .parse()
        .ok()
}

async fn default_branch(cwd: &Path, signal: &Abort) -> Option<String> {
    let args = [
        "symbolic-ref",
        "--short",
        "--quiet",
        "refs/remotes/origin/HEAD",
    ];
    if let Some(remote) = git_line(cwd, &args, signal).await {
        return Some(remote);
    }
    for candidate in ["origin/main", "origin/master", "main", "master"] {
        if commit_of(cwd, candidate, signal).await.is_some() {
            return Some(candidate.to_owned());
        }
    }
    None
}

async fn tree_is_clean(cwd: &Path, signal: &Abort) -> bool {
    let options = GitOptions {
        signal: signal.clone(),
        max_bytes: Some(4096),
        attributes: None,
    };
    let status = git(cwd, &["status", "--porcelain"], &options).await;
    status.ok && fl_base::strings::trim(&status.stdout).is_empty()
}

/// The newest full release reachable from HEAD (else the newest tag). When HEAD is that release
/// and nothing changed since, the one before it, so the preset is not empty.
async fn release_tag(cwd: &Path, head: &str, signal: &Abort) -> Option<String> {
    // The last sort key is the primary one: newest first, and the higher version on a tie.
    let args = [
        "tag",
        "--merged",
        "HEAD",
        "--sort=-version:refname",
        "--sort=-creatordate",
    ];
    let options = GitOptions {
        signal: signal.clone(),
        max_bytes: Some(64 * 1024),
        attributes: None,
    };
    let listed = git(cwd, &args, &options).await;
    if !listed.ok {
        return None;
    }
    let tags: Vec<&str> = listed
        .stdout
        .split('\n')
        .map(fl_base::strings::trim)
        .filter(|t| !t.is_empty())
        .collect();
    let releases: Vec<&str> = tags.iter().copied().filter(|t| is_release_tag(t)).collect();
    let mut ordered = if releases.is_empty() { tags } else { releases };
    ordered.truncate(TAGS_SCANNED);
    let newest = *ordered.first()?;
    if commit_of(cwd, newest, signal).await.as_deref() != Some(head)
        || !tree_is_clean(cwd, signal).await
    {
        return Some(newest.to_owned());
    }
    for tag in &ordered[1..] {
        if commit_of(cwd, tag, signal).await.as_deref() != Some(head) {
            return Some((*tag).to_owned());
        }
    }
    Some(newest.to_owned())
}

/// Resolves a preset, or says why it cannot be started here.
pub(crate) async fn resolve_preset(
    cwd: &Path,
    kind: ReviewPresetKind,
    signal: &Abort,
) -> std::result::Result<ChangeRange, Unavailable> {
    use ReviewPresetIssue as Issue;
    use ReviewPresetKind as Kind;
    if !is_git_repo(cwd, signal).await {
        return Err(match repository_refusal(cwd, signal).await {
            Some(words) => Unavailable {
                issue: Issue::GitFailed,
                detail: Some(words),
            },
            None => unavailable(Issue::NoGit),
        });
    }
    let head = commit_of(cwd, "HEAD", signal).await;
    if kind == Kind::Uncommitted {
        let base = match head {
            Some(head) => head,
            None => empty_tree(cwd, signal).await,
        };
        return Ok(ChangeRange {
            base,
            untracked: true,
            ..ChangeRange::default()
        });
    }
    let head = head.ok_or_else(|| unavailable(Issue::NoCommits))?;
    let committed = |base, detail, commits| ChangeRange {
        base,
        head: Some(head.clone()),
        detail: Some(detail),
        untracked: false,
        commits,
    };
    match kind {
        Kind::LastCommit => {
            let base = match commit_of(cwd, "HEAD~1", signal).await {
                Some(parent) => parent,
                None if cut_by_clone(cwd, signal).await => {
                    return Err(unavailable(Issue::Shallow));
                }
                None => empty_tree(cwd, signal).await,
            };
            let subject = git_line(cwd, &["log", "-1", "--pretty=%s"], signal).await;
            Ok(ChangeRange {
                base,
                head: Some(head),
                detail: subject,
                untracked: false,
                commits: Some(1),
            })
        }
        Kind::Unpushed => {
            let args = [
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ];
            let upstream = git_line(cwd, &args, signal).await;
            let upstream = upstream.ok_or_else(|| unavailable(Issue::NoUpstream))?;
            let base = git_line(cwd, &["merge-base", &upstream, "HEAD"], signal).await;
            let base = base.ok_or_else(|| unavailable(Issue::NoUpstream))?;
            let commits = count_commits(cwd, &base, &head, signal).await;
            Ok(committed(base, upstream, commits))
        }
        Kind::Branch => {
            let trunk = default_branch(cwd, signal).await;
            let trunk = trunk.ok_or_else(|| unavailable(Issue::NoDefaultBranch))?;
            let current = git_line(cwd, &["branch", "--show-current"], signal).await;
            if current.is_some_and(|c| trunk == c || trunk.ends_with(&format!("/{c}"))) {
                return Err(Unavailable {
                    issue: Issue::OnDefaultBranch,
                    detail: Some(trunk),
                });
            }
            let base = git_line(cwd, &["merge-base", &trunk, "HEAD"], signal).await;
            let base = base.ok_or_else(|| unavailable(Issue::NoDefaultBranch))?;
            let commits = count_commits(cwd, &base, &head, signal).await;
            let detail = Some(trunk);
            Ok(ChangeRange {
                base,
                head: None,
                detail,
                untracked: true,
                commits,
            })
        }
        Kind::Uncommitted | Kind::SinceRelease => {
            let tag = release_tag(cwd, &head, signal).await;
            let tag = tag.ok_or_else(|| unavailable(Issue::NoReleaseTag))?;
            let base = commit_of(cwd, &tag, signal).await;
            let base = base.ok_or_else(|| unavailable(Issue::NoReleaseTag))?;
            let commits = count_commits(cwd, &base, &head, signal).await;
            Ok(ChangeRange {
                base,
                head: None,
                detail: Some(tag),
                untracked: true,
                commits,
            })
        }
    }
}

/// One revision is that commit alone. Two, or `a..b` in the first field, are everything `b` has
/// on top of its merge base with `a`.
pub(super) async fn resolve_range(
    cwd: &Path,
    from: &str,
    to: Option<&str>,
    signal: &Abort,
) -> Result<ChangeRange> {
    let mut start = fl_base::strings::trim(from);
    let mut end = fl_base::strings::trim(to.unwrap_or_default());
    if end.is_empty()
        && let Some(dots) = start.find("..").filter(|at| *at > 0)
    {
        let rest = &start[dots + 2..];
        end = rest.strip_prefix('.').unwrap_or(rest);
        start = &start[..dots];
    }
    if !safe_ref(start) || (!end.is_empty() && !safe_ref(end)) {
        return Err(Error::invalid("This revision name cannot be used."));
    }
    let unknown = |name: &str| Error::invalid(format!("Unknown revision: {name}"));
    let first = commit_of(cwd, start, signal)
        .await
        .ok_or_else(|| unknown(start))?;
    if end.is_empty() {
        let base = match commit_of(cwd, &format!("{first}~1"), signal).await {
            Some(parent) => parent,
            None if cut_by_clone(cwd, signal).await => {
                return Err(Error::invalid(
                    "This clone is shallow: the parent of that commit is not here.",
                ));
            }
            None => empty_tree(cwd, signal).await,
        };
        let subject = git_line(cwd, &["log", "-1", "--pretty=%s", &first], signal).await;
        return Ok(ChangeRange {
            base,
            head: Some(first),
            detail: subject,
            untracked: false,
            commits: Some(1),
        });
    }
    let last = commit_of(cwd, end, signal)
        .await
        .ok_or_else(|| unknown(end))?;
    let base = git_line(cwd, &["merge-base", &first, &last], signal)
        .await
        .unwrap_or(first);
    let commits = count_commits(cwd, &base, &last, signal).await;
    let detail = Some(format!("{start}..{end}"));
    Ok(ChangeRange {
        base,
        head: Some(last),
        detail,
        untracked: false,
        commits,
    })
}
