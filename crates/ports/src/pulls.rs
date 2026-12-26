//! Pull requests, as the `github` tool works on them.

use std::path::{Path, PathBuf};

use fl_base::{Abort, BoxFuture, Result};
use fl_proto::str_enum;
use fl_proto_services::git::{Pull, PullAct, PullDetail, PullLinks};
use serde::{Deserialize, Serialize};

/// A repository on GitHub, with the folder of its checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubRepo {
    pub cwd: PathBuf,
    /// `github.com` or the host of an own server.
    pub host: String,
    /// `owner/name`.
    pub repo: String,
    /// Repository of the local branch when the pull request goes to the one it was forked from.
    pub head_repo: Option<String>,
}

str_enum!(PullListState { Open = "open", Closed = "closed", Merged = "merged", All = "all" });
str_enum!(PullInvolvement { All = "all", Authored = "authored", Reviewing = "reviewing" });
str_enum!(PullVerdict { Approve = "approve", RequestChanges = "request_changes", Comment = "comment" });
str_enum!(PullOpenState { Open = "open", Closed = "closed" });

/// Which pull requests to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullListOptions {
    pub state: PullListState,
    pub involvement: Option<PullInvolvement>,
    pub query: Option<String>,
    pub limit: usize,
}

/// A pull request to open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullCreate {
    pub title: String,
    pub body: String,
    pub draft: bool,
    /// The default branch when absent.
    pub base: Option<String>,
}

/// The pull request of a branch.
#[derive(Debug, Clone, PartialEq)]
pub struct PullCreated {
    pub pull: Pull,
    /// False when the branch already had one.
    pub opened: bool,
}

/// Fields of a pull request to change; absent ones stay.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullUpdate {
    pub title: Option<String>,
    pub body: Option<String>,
    pub base: Option<String>,
    pub draft: Option<bool>,
    pub state: Option<PullOpenState>,
    /// All labels it should have.
    pub labels: Option<Vec<String>>,
    /// People to ask for a review.
    pub reviewers: Option<Vec<String>>,
}

/// A comment on a line of a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullLineComment {
    pub path: String,
    pub line: u32,
    pub body: String,
}

/// A review to post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullReview {
    pub verdict: PullVerdict,
    pub body: Option<String>,
    pub comments: Vec<PullLineComment>,
}

/// Pull requests of the repository a folder belongs to. `path` is the folder of the chat.
pub trait PullRequests: Send + Sync {
    /// The repository of a folder and the number of the pull request: the given one, or that of the
    /// current branch.
    fn target<'a>(
        &'a self,
        path: &'a Path,
        number: Option<u64>,
        signal: Abort,
    ) -> BoxFuture<'a, Result<(GitHubRepo, u64)>>;

    fn list<'a>(
        &'a self,
        path: &'a Path,
        options: PullListOptions,
        signal: Abort,
    ) -> BoxFuture<'a, Result<(GitHubRepo, Vec<Pull>)>>;

    /// Pushes the branch, opens its pull request and links it to the chat.
    fn create<'a>(
        &'a self,
        path: &'a Path,
        session_id: &'a str,
        input: PullCreate,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullCreated>>;

    /// Merges, closes or does another operation of the pull request card.
    fn act<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        action: PullAct,
        session_id: Option<&'a str>,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>>;

    fn update<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        update: PullUpdate,
        session_id: &'a str,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>>;

    fn review<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        review: PullReview,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>>;

    /// Lets the chat hear of checks and comments on the pull request, or no longer.
    fn set_watch<'a>(
        &'a self,
        session_id: &'a str,
        repo: &'a GitHubRepo,
        number: u64,
        watching: bool,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullLinks>>;
}

/// The patch of a pull request, cut where it is too long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullDiff {
    pub text: String,
    pub truncated: bool,
}

/// The logs of the failed checks, with the page they stand on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullLogs {
    pub output: String,
    pub url: String,
}

/// What the `github` tool reads of a pull request beside [`PullRequests`].
pub trait PullReads: Send + Sync {
    /// State, checks, threads, reviews and comments.
    fn view<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>>;

    /// `gh pr diff`.
    fn diff<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDiff>>;

    /// The last `lines` lines of each failed check, or of the one named `check`.
    fn failed_logs<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        check: Option<&'a str>,
        lines: usize,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullLogs>>;
}
