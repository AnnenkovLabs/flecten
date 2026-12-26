//! What GitHub answers and delivers, cut to the fields that are read.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

fn text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct User {
    pub login: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
}

pub(crate) fn login(user: &Option<User>) -> &str {
    user.as_ref().map_or("", |user| user.login.as_str())
}

pub(crate) fn who(user: &Option<User>) -> &str {
    user.as_ref().map_or("unknown", |user| user.login.as_str())
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Label {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Comment {
    pub id: i64,
    pub html_url: String,
    #[serde(default, deserialize_with = "text")]
    pub body: String,
    pub user: Option<User>,
    pub created_at: String,
    pub issue_url: Option<String>,
    pub pull_request_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Issue {
    pub number: i64,
    pub title: String,
    #[serde(default, deserialize_with = "text")]
    pub body: String,
    pub state: String,
    pub html_url: String,
    pub user: Option<User>,
    pub labels: Vec<Label>,
    pub created_at: String,
    pub pull_request: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Repo {
    pub full_name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Ref {
    #[serde(rename = "ref")]
    pub name: String,
    pub sha: String,
    pub repo: Option<Repo>,
}

impl Ref {
    pub fn in_repo(&self, repo: &str) -> bool {
        self.repo.as_ref().is_some_and(|own| own.full_name == repo)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Pull {
    pub number: i64,
    pub title: String,
    #[serde(default, deserialize_with = "text")]
    pub body: String,
    pub state: String,
    pub html_url: String,
    pub user: Option<User>,
    pub draft: Option<bool>,
    pub merged_at: Option<String>,
    pub mergeable_state: Option<String>,
    pub head: Ref,
    pub base: Ref,
    pub changed_files: Option<i64>,
    pub created_at: Option<String>,
    pub node_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PullFile {
    pub filename: String,
    #[serde(default)]
    pub additions: i64,
    #[serde(default)]
    pub deletions: i64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Message {
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Commit {
    pub commit: Message,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Review {
    pub state: String,
    #[serde(default, deserialize_with = "text")]
    pub body: String,
    pub user: Option<User>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Slug {
    pub slug: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Output {
    #[serde(default, deserialize_with = "text")]
    pub title: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct CheckRun {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub html_url: Option<String>,
    pub app: Option<Slug>,
    pub output: Option<Output>,
    /// Only a delivery names them.
    #[serde(default)]
    pub pull_requests: Vec<Numbered>,
}

impl CheckRun {
    pub fn slug(&self) -> Option<&str> {
        self.app.as_ref().map(|app| app.slug.as_str())
    }
    pub fn result(&self) -> &str {
        self.conclusion.as_deref().unwrap_or(&self.status)
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct CheckRuns {
    pub check_runs: Vec<CheckRun>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Numbered {
    pub number: i64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct IssueEvent {
    pub event: String,
    pub actor: Option<User>,
    pub label: Option<Label>,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Search {
    pub items: Vec<Issue>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Created {
    pub id: i64,
    pub html_url: String,
    pub number: Option<i64>,
}
