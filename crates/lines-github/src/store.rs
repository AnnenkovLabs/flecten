//! What the GitHub channel remembers between runs. Secrets are not here; they live in the profile
//! secrets.

use std::sync::{Mutex, MutexGuard};

use fl_atlas::lines::{Files, Saving};
use fl_base::{Error, Result};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::hub::Origin;
use crate::lock;

const FILE: &str = "github.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppRecord {
    pub id: i64,
    pub slug: String,
    pub bot_login: String,
    /// What the App asks for on GitHub; unknown until the first refresh.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<IndexMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepositoryRecord {
    pub full_name: String,
    pub default_branch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct InstallationRecord {
    pub id: i64,
    pub account: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    /// What this installation accepted, and its page on GitHub.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub repositories: Vec<RepositoryRecord>,
}

/// A task delegated for a GitHub thread.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Binding {
    pub repo: String,
    pub number: i64,
    pub line_id: String,
}

/// A conflicted pull request whose merge the runtime prepared in a sandbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct MergeRecord {
    pub repo: String,
    pub number: i64,
    /// Branch of the pull request, which receives the merge commit.
    pub branch: String,
    /// Branch the pull request targets, merged into the head.
    pub base: String,
    /// The files that held conflict markers when the sandbox was cut.
    pub files: Vec<String>,
    /// Files whose conflict has no markers, each with the reason; pushing asks the person.
    #[serde(default)]
    pub unsettled: Vec<String>,
}

/// The one comment a line keeps per issue or pull request.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommentRecord {
    pub line_id: String,
    /// The line's latest `reply` text.
    #[serde(default)]
    pub text: String,
    /// The progress block of the task running for this thread, or the last one when it settled.
    #[serde(default)]
    pub block: String,
    #[serde(default)]
    pub settled: bool,
    /// The line posted its result after the task settled: the block moves into a collapsed section.
    #[serde(default)]
    pub wrapped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_id: Option<i64>,
    #[serde(default)]
    pub pull: bool,
    /// When the record last changed; old ones are dropped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Checks {
    Pending,
    Failed,
    Passed,
}

/// A pull request of a dependency bot: its checks, and whether the line heard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Update {
    pub sha: String,
    pub status: Checks,
    pub told: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Data {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<AppRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person_login: Option<String>,
    pub installations: Vec<InstallationRecord>,
    pub refreshed_at: i64,
    pub etags: IndexMap<String, String>,
    /// Per repository and feed: the newest `created_at` already handled.
    pub cursors: IndexMap<String, String>,
    /// Issues carrying the `flecten` label at the last poll, per repository.
    pub labelled: IndexMap<String, Vec<i64>>,
    /// Events already handled, by id and time.
    pub seen: IndexMap<String, i64>,
    /// Turn origins by the dedupe key of the event that started the turn.
    pub origins: IndexMap<String, Origin>,
    /// `repo#number`: the head and base commits last examined for a merge conflict.
    pub heads: IndexMap<String, String>,
    pub described: Vec<String>,
    pub label_ready: Vec<String>,
    pub comments: IndexMap<String, CommentRecord>,
    /// `project/sessionId` of a task delegated for a GitHub thread.
    pub binds: IndexMap<String, Binding>,
    /// Sandbox id of a prepared merge, until its resolution is pushed.
    pub merges: IndexMap<String, MergeRecord>,
    pub updates: IndexMap<String, IndexMap<String, Update>>,
    /// Critical and high Dependabot alerts already seen, per repository.
    pub alerts: IndexMap<String, Vec<i64>>,
}

pub(crate) struct Store {
    data: Mutex<Data>,
    files: Files,
}

impl Store {
    pub fn read(files: Files) -> Result<Self> {
        let data = match files.read(FILE)? {
            Some(value) => fl_base::json::from_value(value)
                .map_err(|error| Error::invalid(format!("{FILE}: {error}")))?,
            None => Data::default(),
        };
        Ok(Self {
            data: Mutex::new(data),
            files,
        })
    }

    /// Never held across an await.
    pub fn data(&self) -> MutexGuard<'_, Data> {
        lock(&self.data)
    }

    /// Queues the write of the data as it is now.
    pub fn save(&self) -> Saving {
        // Queued under the lock, so a later state is never overwritten by an earlier one.
        let data = self.data();
        match serde_json::to_value(&*data) {
            Ok(value) => self.files.save(FILE, &value),
            Err(error) => Box::pin(async move { Err(error.into()) }),
        }
    }
}

pub(crate) fn thread_key(repo: &str, number: i64) -> String {
    format!("{repo}#{number}")
}
