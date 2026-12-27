//! The checks of a commit, as GitHub answers them.

use serde::Deserialize;

use super::responses::{Connection, Nodes};

#[derive(Deserialize)]
pub(super) struct Url {
    pub url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CheckSuite {
    pub workflow_run: Option<Url>,
}

/// The checks an app runs on a commit, all of them as one.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CommitSuite {
    status: String,
    workflow_run: Option<Url>,
}

impl CommitSuite {
    /// A workflow of GitHub Actions that has not ended. Other apps leave theirs queued for ever.
    pub fn runs(&self) -> bool {
        self.workflow_run.is_some() && self.status != "COMPLETED"
    }
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
pub(super) enum Check {
    #[serde(rename_all = "camelCase")]
    CheckRun {
        id: String,
        name: String,
        #[serde(rename = "status")]
        _status: String,
        conclusion: Option<String>,
        summary: Option<String>,
        details_url: Option<String>,
        url: Option<String>,
        started_at: Option<String>,
        completed_at: Option<String>,
        is_required: bool,
        check_suite: Option<CheckSuite>,
    },
    #[serde(rename_all = "camelCase")]
    StatusContext {
        id: String,
        context: String,
        state: String,
        description: Option<String>,
        target_url: Option<String>,
        created_at: Option<String>,
        is_required: bool,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PageInfo {
    pub has_next_page: bool,
    pub end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CheckPage {
    #[serde(flatten)]
    pub list: Connection<Check>,
    pub page_info: PageInfo,
}

#[derive(Deserialize)]
pub(super) struct CheckRollup {
    pub contexts: CheckPage,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CheckCommit {
    /// Absent from the further pages of the checks.
    pub check_suites: Option<Nodes<CommitSuite>>,
    pub status_check_rollup: Option<CheckRollup>,
}

#[derive(Deserialize)]
pub(super) struct CommitNode<T> {
    pub commit: T,
}

#[derive(Deserialize)]
pub(super) struct ChecksRepository {
    pub object: Option<CheckCommit>,
}

#[derive(Deserialize)]
pub(super) struct ChecksResponse {
    pub repository: Option<ChecksRepository>,
}
