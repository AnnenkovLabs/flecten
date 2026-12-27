//! The repository of a chat and the pull requests of its branches.

mod pull;

pub use pull::*;

use fl_proto::check::{count, join, len, opt_len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

str_enum!(
    /// Whether pull requests work here, and if not, what is missing.
    GitHubAccess {
        Ready = "ready", NoRemote = "no_remote", OtherHost = "other_host", NoGh = "no_gh",
        SignedOut = "signed_out",
    }
);
str_enum!(GitFileState {
    Added = "added", Modified = "modified", Deleted = "deleted", Renamed = "renamed",
    Conflicted = "conflicted",
});
str_enum!(GitOperation { Merge = "merge", Rebase = "rebase", CherryPick = "cherry-pick", Revert = "revert" });
str_enum!(GitAction {
    Commit = "commit", CommitPush = "commit_push", CommitPushPull = "commit_push_pull",
    Push = "push", OpenPull = "open_pull", Update = "update", Init = "init",
});
str_enum!(GitStep {
    Branch = "branch", Message = "message", Commit = "commit", Push = "push",
    Describe = "describe", Pull = "pull",
});
str_enum!(GitUnwritten { Commit = "commit", Pull = "pull" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitFile {
    /// Relative to the top folder of the repository.
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    pub state: GitFileState,
    pub insertions: u64,
    pub deletions: u64,
    /// Staged in part and changed again. A commit of the panel takes the whole file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitRemote {
    pub name: String,
    pub host: String,
    pub repo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitSandbox {
    pub id: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub repository: bool,
    /// Folder the chat works in: the project, or the worktree of the chat.
    pub cwd: String,
    /// Null on a detached HEAD and outside a repository.
    #[serde(deserialize_with = "Option::deserialize")]
    pub branch: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub default_branch: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub remote: Option<GitRemote>,
    /// The repository has at least one remote, on any host.
    pub has_remote: bool,
    pub has_upstream: bool,
    /// Against the upstream; without one, commits that are on no remote branch.
    pub ahead: u64,
    pub behind: u64,
    pub ahead_of_default: u64,
    pub files: Vec<GitFile>,
    /// The list of files is longer than what is sent.
    pub truncated: bool,
    pub insertions: u64,
    pub deletions: u64,
    /// A merge, rebase, cherry-pick or revert that waits to be finished.
    #[serde(deserialize_with = "Option::deserialize")]
    pub operation: Option<GitOperation>,
    /// The worktree of this chat, when it has its own.
    #[serde(deserialize_with = "Option::deserialize")]
    pub sandbox: Option<GitSandbox>,
    pub access: GitHubAccess,
    /// The pull request of the current branch: the open one, else the latest.
    #[serde(deserialize_with = "Option::deserialize")]
    pub pull: Option<Pull>,
}

/// `git.run`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum GitRun {
    #[serde(rename = "git.run", rename_all = "camelCase")]
    Run {
        /// Picked by the client: names the progress events and the cancel command.
        action_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        action: GitAction,
        /// The action stops before any change when the checkout moved.
        #[serde(deserialize_with = "Option::deserialize")]
        expected_branch: Option<String>,
        /// Empty or absent: written from the changes.
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        /// Absent: every changed file.
        #[serde(skip_serializing_if = "Option::is_none")]
        paths: Option<Vec<String>>,
        /// Moves the work to a new branch first.
        #[serde(skip_serializing_if = "Option::is_none")]
        new_branch: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        draft: Option<bool>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitCommit {
    pub sha: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitResult {
    #[serde(deserialize_with = "Option::deserialize")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<GitCommit>,
    pub pushed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<Pull>,
    /// False when an open pull request of the branch was already there.
    pub opened: bool,
    /// Texts the model did not answer for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unwritten: Option<Vec<GitUnwritten>>,
    pub status: GitStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranch {
    pub name: String,
    pub current: bool,
    pub default: bool,
    /// Only on the remote so far; switching creates the local branch.
    pub remote: bool,
    /// Folder of another worktree that has this branch checked out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    pub updated_at: String,
}

/// Pull requests of the chats of a project, by session id.
pub type PullLinks = IndexMap<String, Vec<PullLink>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum GitEvent {
    /// The repository of the project or of a chat's worktree changed.
    #[serde(rename = "git.changed")]
    Changed { cwd: String },
    #[serde(rename = "git.progress", rename_all = "camelCase")]
    Progress {
        action_id: String,
        step: GitStep,
        /// Latest line a hook or git printed.
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<String>,
    },
    #[serde(rename = "pulls.changed")]
    PullsChanged { links: PullLinks },
}

impl Validate for GitStatus {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.pull.validate(&join(path, "pull"))
    }
}

impl Validate for GitRun {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let GitRun::Run {
            action_id,
            session_id,
            message,
            paths,
            ..
        } = self;
        len(action_id, 1, 64, path, "actionId")?;
        opt_len(session_id, 1, usize::MAX, path, "sessionId")?;
        opt_len(message, 0, 10_000, path, "message")?;
        if let Some(paths) = paths {
            count(paths.len(), 1, 5000, path, "paths")?;
            paths
                .iter()
                .try_for_each(|item| len(item, 1, usize::MAX, path, "paths"))?;
        }
        Ok(())
    }
}

impl Validate for GitResult {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.pull.validate(&join(path, "pull"))?;
        self.status.validate(&join(path, "status"))
    }
}

impl Validate for GitFile {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for GitBranch {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for GitEvent {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            GitEvent::PullsChanged { links } => links
                .values_mut()
                .try_for_each(|list| list.validate(&join(path, "links"))),
            _ => Ok(()),
        }
    }
}

parsed!(GitStatus, GitRun, GitResult, GitFile, GitBranch, GitEvent);
