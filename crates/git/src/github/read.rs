//! Reading pull requests.

use std::collections::HashMap;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_ports::{GitHubRepo, PullInvolvement, PullListOptions, PullListState};
use fl_proto_services::git::{Pull, PullDetail};
use serde_json::{Value, json};

use super::api::{FailureKind, failure, graphql, parse, unexpected};
use super::detail::{associations, detail, workflow};
use super::map;
use super::queries::{BRANCH_PULLS, LIST_PULLS, PULL_CHECKS, PULL_DETAIL, REPOSITORY_PARENT};
use super::responses::{
    BranchResponse, ChecksResponse, DetailResponse, ListResponse, State, Summary,
};
use crate::git::{Binary, RunOptions, run};

const DEADLINE: Duration = Duration::from_secs(30);

/// The Actions run behind a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workflow {
    /// `owner/name`.
    pub repo: String,
    pub id: String,
}

/// A pull request with what writing to it and watching it need.
#[derive(Debug, Clone, PartialEq)]
pub struct PullSnapshot {
    pub detail: PullDetail,
    /// The GraphQL id.
    pub id: String,
    /// Login of the signed-in person.
    pub viewer: String,
    /// When each comment of a member or bot last changed, by comment id.
    pub associations: HashMap<String, String>,
    /// By check id.
    pub workflows: HashMap<String, Workflow>,
}

pub(super) fn variables(repo: &GitHubRepo) -> Value {
    let (owner, name) = repo.repo.split_once('/').unwrap_or((&repo.repo, ""));
    json!({ "owner": owner, "name": name })
}

fn with(repo: &GitHubRepo, more: Value) -> Value {
    let mut all = variables(repo);
    if let (Some(all), Value::Object(more)) = (all.as_object_mut(), more) {
        all.extend(more);
    }
    all
}

fn missing() -> fl_base::Error {
    failure(FailureKind::NotFound, "Pull request not found.")
}

pub fn read_pull_snapshot<'a>(
    repo: &'a GitHubRepo,
    number: u64,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<PullSnapshot>> {
    Box::pin(async move {
        let signal = signal.with_timeout(DEADLINE);
        let asked = with(repo, json!({ "number": number }));
        let response: DetailResponse =
            graphql(&repo.cwd, &repo.host, PULL_DETAIL, asked, &signal).await?;
        let viewer = response.viewer.login;
        let mut repository = response.repository.ok_or_else(missing)?;
        let mut pull = repository.pull_request.take().ok_or_else(missing)?;
        let head = std::mem::take(&mut pull.commits).into_present().next();
        let (suites, rollup) = head.map_or((None, None), |node| {
            (node.commit.check_suites, node.commit.status_check_rollup)
        });
        // Later jobs of a workflow have no check yet, so the checks alone can look finished.
        let running = suites.is_some_and(|suites| suites.present().any(|suite| suite.runs()));
        let mut contexts = rollup.map(|rollup| rollup.contexts);
        let mut checks = Vec::new();
        while let Some(page) = contexts.take() {
            checks.extend(page.list.into_present());
            let next = page
                .page_info
                .end_cursor
                .filter(|cursor| !cursor.is_empty());
            let Some(cursor) = next.filter(|_| page.page_info.has_next_page) else {
                break;
            };
            let head = &pull.fields.head_ref_oid;
            let asked = with(
                repo,
                json!({ "number": number, "head": head, "cursor": cursor }),
            );
            let response: ChecksResponse =
                graphql(&repo.cwd, &repo.host, PULL_CHECKS, asked, &signal).await?;
            contexts = response
                .repository
                .and_then(|repository| repository.object)
                .and_then(|commit| commit.status_check_rollup)
                .map(|rollup| rollup.contexts);
        }
        Ok(PullSnapshot {
            detail: detail(&repository, &pull, &checks, running)?,
            associations: associations(&pull),
            workflows: checks.iter().filter_map(workflow).collect(),
            id: pull.fields.id,
            viewer,
        })
    })
}

pub fn read_pull<'a>(
    repo: &'a GitHubRepo,
    number: u64,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<PullDetail>> {
    Box::pin(async move { Ok(read_pull_snapshot(repo, number, signal).await?.detail) })
}

/// The repository `repo` was forked from, `owner/name`.
pub fn parent_of<'a>(
    repo: &'a GitHubRepo,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<Option<String>>> {
    Box::pin(async move {
        let signal = signal.with_timeout(DEADLINE);
        let asked = variables(repo);
        let data: Value = graphql(&repo.cwd, &repo.host, REPOSITORY_PARENT, asked, &signal).await?;
        let parent = &data["repository"]["parent"]["nameWithOwner"];
        Ok(parent.as_str().map(str::to_owned))
    })
}

/// The open pull request of a branch, else the latest one whose head the branch contains.
pub fn pull_of_branch<'a>(
    repo: &'a GitHubRepo,
    branch: &'a str,
    head_owner: &'a str,
    signal: &'a Abort,
    open_only: bool,
) -> BoxFuture<'a, Result<Option<Pull>>> {
    Box::pin(async move {
        let signal = signal.with_timeout(DEADLINE);
        let name = repo.repo.split('/').nth(1).unwrap_or_default();
        let head_repo = match &repo.head_repo {
            Some(head) => head.to_lowercase(),
            None => format!("{head_owner}/{name}").to_lowercase(),
        };
        let rounds: &[&[&str]] = &[&["OPEN"], &["CLOSED", "MERGED"]];
        for states in &rounds[..if open_only { 1 } else { 2 }] {
            let mut cursor: Option<String> = None;
            loop {
                let asked = with(
                    repo,
                    json!({ "branch": branch, "states": states, "cursor": cursor }),
                );
                let response: BranchResponse =
                    graphql(&repo.cwd, &repo.host, BRANCH_PULLS, asked, &signal).await?;
                let page = response
                    .repository
                    .ok_or_else(|| failure(FailureKind::NotFound, "GitHub repository not found."))?
                    .pull_requests;
                for entry in page.nodes.iter().flatten() {
                    let from = entry.fields.head_repository.as_ref();
                    let ours =
                        from.is_some_and(|from| from.name_with_owner.to_lowercase() == head_repo);
                    if !ours {
                        continue;
                    }
                    if matches!(entry.fields.state, State::Open) {
                        return map::summary(entry).map(Some);
                    }
                    let head = &entry.fields.head_ref_oid;
                    let args = ["merge-base", "--is-ancestor", "--", head, "HEAD"];
                    let options = RunOptions::with_signal(&signal);
                    if run(Binary::Git, &repo.cwd, &args, &options).await.ok {
                        return map::summary(entry).map(Some);
                    }
                }
                cursor = page
                    .page_info
                    .end_cursor
                    .filter(|_| page.page_info.has_next_page);
                if cursor.as_ref().is_none_or(|cursor| cursor.is_empty()) {
                    break;
                }
            }
        }
        Ok(None)
    })
}

pub fn list_pulls<'a>(
    repo: &'a GitHubRepo,
    options: &'a PullListOptions,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<Vec<Pull>>> {
    Box::pin(async move {
        let own = format!("repo:{}", repo.repo);
        let state = match options.state {
            PullListState::Closed => "is:closed is:unmerged",
            PullListState::All => "",
            PullListState::Open => "is:open",
            PullListState::Merged => "is:merged",
        };
        let involvement = match options.involvement {
            Some(PullInvolvement::Authored) => "author:@me",
            Some(PullInvolvement::Reviewing) => "review-requested:@me",
            _ => "",
        };
        let text = options.query.as_deref().unwrap_or_default();
        let query: Vec<&str> = [&own, "is:pr", state, involvement, text, "sort:updated-desc"]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        let asked = json!({ "query": query.join(" "), "limit": options.limit.min(100) });
        let response: ListResponse =
            graphql(&repo.cwd, &repo.host, LIST_PULLS, asked, signal).await?;
        let mut pulls = Vec::new();
        for node in response.search.present() {
            match node["__typename"].as_str() {
                Some("PullRequest") => {
                    let entry: Summary = parse(node.clone())?;
                    let repository = &entry.fields.repository.name_with_owner;
                    if repository.to_lowercase() == repo.repo.to_lowercase() {
                        pulls.push(map::summary(&entry)?);
                    }
                }
                Some(_) => {}
                None => return Err(unexpected()),
            }
        }
        Ok(pulls)
    })
}
