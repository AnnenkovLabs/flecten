//! What GitHub answers to the queries.

use serde::Deserialize;

pub(super) use super::check_responses::{Check, CheckCommit, ChecksResponse, CommitNode, PageInfo};

use serde_json::Value;

#[derive(Deserialize)]
pub(super) struct Nodes<T> {
    nodes: Vec<Option<T>>,
}

impl<T> Default for Nodes<T> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

impl<T> Nodes<T> {
    pub fn into_present(self) -> impl Iterator<Item = T> {
        self.nodes.into_iter().flatten()
    }

    pub fn present(&self) -> impl Iterator<Item = &T> {
        self.nodes.iter().flatten()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Connection<T> {
    total_count: u64,
    nodes: Vec<Option<T>>,
}

impl<T> Connection<T> {
    pub fn into_present(self) -> impl Iterator<Item = T> {
        self.nodes.into_iter().flatten()
    }

    pub fn present(&self) -> impl Iterator<Item = &T> {
        self.nodes.iter().flatten()
    }

    /// GitHub holds more than this page.
    pub fn more(&self) -> bool {
        self.total_count > self.nodes.len() as u64
    }
}

#[derive(Deserialize, Clone)]
pub(super) struct Login {
    pub login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NamedRepository {
    pub name_with_owner: String,
}

#[derive(Deserialize)]
pub(super) struct StateCount {
    pub count: u64,
    pub state: String,
}

#[derive(Deserialize)]
pub(super) struct Author {
    pub login: String,
    #[serde(rename = "__typename")]
    pub kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Comment {
    pub id: String,
    pub author: Option<Author>,
    pub author_association: String,
    pub body: String,
    pub url: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum ReviewState {
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
    Pending,
}

#[derive(Deserialize)]
pub(super) struct Review {
    #[serde(flatten)]
    pub comment: Comment,
    pub state: ReviewState,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum State {
    Open,
    Closed,
    Merged,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum Decision {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PullFields {
    pub id: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: Option<Login>,
    pub state: State,
    pub is_draft: bool,
    pub head_ref_name: String,
    pub head_ref_oid: String,
    pub base_ref_name: String,
    pub review_decision: Option<Decision>,
    pub mergeable: String,
    pub merge_state_status: String,
    pub additions: u64,
    pub deletions: u64,
    pub updated_at: String,
    pub repository: NamedRepository,
    pub head_repository: Option<NamedRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Counts {
    pub check_run_counts_by_state: Vec<StateCount>,
    pub status_context_counts_by_state: Vec<StateCount>,
}

#[derive(Deserialize)]
pub(super) struct CountRollup {
    pub contexts: Counts,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SummaryCommit {
    pub status_check_rollup: Option<CountRollup>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Resolved {
    pub is_resolved: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Summary {
    #[serde(flatten)]
    pub fields: PullFields,
    pub commits: Nodes<CommitNode<SummaryCommit>>,
    pub review_threads: Connection<Resolved>,
}

#[derive(Deserialize)]
pub(super) struct Name {
    pub name: String,
}

#[derive(Deserialize)]
pub(super) struct Reviewer {
    pub login: Option<String>,
    pub slug: Option<String>,
    pub organization: Option<Login>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReviewRequest {
    pub requested_reviewer: Option<Reviewer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Hunk {
    pub diff_hunk: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Thread {
    pub id: String,
    pub path: String,
    pub line: Option<u64>,
    pub is_resolved: bool,
    pub is_outdated: bool,
    pub first_comment: Nodes<Hunk>,
    pub comments: Connection<Comment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Detail {
    #[serde(flatten)]
    pub fields: PullFields,
    pub body: String,
    pub auto_merge_request: Option<Value>,
    pub labels: Option<Connection<Name>>,
    pub review_requests: Option<Connection<ReviewRequest>>,
    pub commits: Nodes<CommitNode<CheckCommit>>,
    pub review_threads: Connection<Thread>,
    pub reviews: Option<Connection<Review>>,
    pub comments: Connection<Comment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DetailRepository {
    pub pull_request: Option<Detail>,
    pub merge_commit_allowed: bool,
    pub squash_merge_allowed: bool,
    pub rebase_merge_allowed: bool,
    pub viewer_default_merge_method: String,
    pub viewer_permission: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct DetailResponse {
    pub viewer: Login,
    pub repository: Option<DetailRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PullPage {
    pub nodes: Vec<Option<Summary>>,
    pub page_info: PageInfo,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BranchRepository {
    pub pull_requests: PullPage,
}

#[derive(Deserialize)]
pub(super) struct BranchResponse {
    pub repository: Option<BranchRepository>,
}

#[derive(Deserialize)]
pub(super) struct ListResponse {
    pub search: Nodes<Value>,
}
