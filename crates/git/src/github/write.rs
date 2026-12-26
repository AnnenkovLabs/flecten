//! Opening pull requests and the actions of the pull request card.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_ports::GitHubRepo;
use fl_proto_services::git::{PullAct, PullCheckState, PullDetail, PullOperation};
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{FailureKind, failure, graphql, parse, rest, unexpected};
use super::failure::failure_kind;
use super::queries::mutation;
use super::read::{PullSnapshot, read_pull, read_pull_snapshot};

pub(super) const DEADLINE: Duration = Duration::from_secs(120);

const MOVED_HEAD: &str = "New commits arrived in this pull request. Look at them, then merge.";

/// A mutation that answers with the id of what it changed.
pub(super) async fn change(
    repo: &GitHubRepo,
    field: &str,
    kind: &str,
    input: Value,
    signal: &Abort,
    result: &str,
) -> Result<()> {
    let query = mutation(field, kind, &format!("{result} {{ id }}"));
    let data: Value = graphql(
        &repo.cwd,
        &repo.host,
        &query,
        json!({ "input": input }),
        signal,
    )
    .await?;
    data[field][result]["id"]
        .as_str()
        .map(drop)
        .ok_or_else(unexpected)
}

#[derive(Deserialize)]
struct CheckRun {
    id: u64,
    node_id: String,
}

#[derive(Deserialize)]
struct CheckRuns {
    check_runs: Vec<CheckRun>,
}

/// The REST ids of checks known by their GraphQL ids.
pub fn check_run_ids<'a>(
    repo: &'a GitHubRepo,
    sha: &'a str,
    ids: &'a HashSet<String>,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<HashMap<String, u64>>> {
    Box::pin(async move {
        let mut result = HashMap::new();
        let mut page = 1;
        while result.len() < ids.len() {
            let sha: String = url::form_urlencoded::byte_serialize(sha.as_bytes()).collect();
            let path = format!(
                "repos/{}/commits/{sha}/check-runs?per_page=100&page={page}",
                repo.repo
            );
            let response = rest(&repo.cwd, &repo.host, "GET", &path, None, signal).await?;
            let runs: CheckRuns = parse(response)?;
            let last = runs.check_runs.len() < 100;
            let wanted = runs
                .check_runs
                .into_iter()
                .filter(|run| ids.contains(&run.node_id));
            result.extend(wanted.map(|run| (run.node_id, run.id)));
            if last {
                break;
            }
            page += 1;
        }
        Ok(result)
    })
}

async fn rerun(
    repo: &GitHubRepo,
    snapshot: &PullSnapshot,
    check: Option<&str>,
    signal: &Abort,
) -> Result<()> {
    let mut workflows = BTreeSet::new();
    let mut other = HashSet::new();
    for entry in &snapshot.detail.checks {
        let chosen = check.is_none_or(|check| entry.name == check || entry.id == check);
        if entry.state != PullCheckState::Failed || !chosen {
            continue;
        }
        match snapshot.workflows.get(&entry.id) {
            Some(run) => {
                let path = format!(
                    "repos/{}/actions/runs/{}/rerun-failed-jobs",
                    run.repo, run.id
                );
                workflows.insert(path);
            }
            None => {
                other.insert(entry.id.clone());
            }
        }
    }
    let ids = check_run_ids(repo, &snapshot.detail.pull.head_sha, &other, signal).await?;
    let rerequests = ids
        .values()
        .map(|id| format!("repos/{}/check-runs/{id}/rerequest", repo.repo));
    let body = json!({});
    for path in workflows.into_iter().chain(rerequests) {
        // GitHub answers with an empty object or nothing; neither says more than the status.
        rest(&repo.cwd, &repo.host, "POST", &path, Some(&body), signal).await?;
    }
    Ok(())
}

pub(super) fn simple(operation: &PullOperation) -> Option<(&'static str, &'static str)> {
    Some(match operation {
        PullOperation::Ready => (
            "markPullRequestReadyForReview",
            "MarkPullRequestReadyForReviewInput",
        ),
        PullOperation::Draft => (
            "convertPullRequestToDraft",
            "ConvertPullRequestToDraftInput",
        ),
        PullOperation::Close => ("closePullRequest", "ClosePullRequestInput"),
        PullOperation::Reopen => ("reopenPullRequest", "ReopenPullRequestInput"),
        PullOperation::CancelAutoMerge => (
            "disablePullRequestAutoMerge",
            "DisablePullRequestAutoMergeInput",
        ),
        PullOperation::UpdateBranch => ("updatePullRequestBranch", "UpdatePullRequestBranchInput"),
        _ => return None,
    })
}

async fn apply(
    repo: &GitHubRepo,
    action: &PullAct,
    snapshot: &PullSnapshot,
    signal: &Abort,
) -> Result<()> {
    let id = &snapshot.id;
    match &action.operation {
        PullOperation::Merge {
            method,
            head_sha,
            auto,
        } => {
            if snapshot.detail.pull.head_sha != *head_sha {
                return Err(failure(FailureKind::Invalid, MOVED_HEAD));
            }
            let (field, kind) = match auto {
                Some(true) => (
                    "enablePullRequestAutoMerge",
                    "EnablePullRequestAutoMergeInput",
                ),
                _ => ("mergePullRequest", "MergePullRequestInput"),
            };
            let input = json!({
                "pullRequestId": id,
                "mergeMethod": method.as_str().to_uppercase(),
                "expectedHeadOid": head_sha,
            });
            let merged = change(repo, field, kind, input, signal, "pullRequest").await;
            if let Err(error) = merged {
                if failure_kind(&error) != Some(FailureKind::Invalid) {
                    return Err(error);
                }
                let latest = read_pull(repo, action.number, signal).await;
                if latest.is_ok_and(|latest| latest.pull.head_sha != *head_sha) {
                    return Err(failure(FailureKind::Invalid, MOVED_HEAD));
                }
                return Err(error);
            }
        }
        PullOperation::Comment { body } => {
            let query = mutation(
                "addComment",
                "AddCommentInput",
                "commentEdge { node { id } }",
            );
            let input = json!({ "input": { "subjectId": id, "body": body } });
            let data: Value = graphql(&repo.cwd, &repo.host, &query, input, signal).await?;
            data["addComment"]["commentEdge"]["node"]["id"]
                .as_str()
                .ok_or_else(unexpected)?;
        }
        PullOperation::Reply { thread_id, body } => {
            let input = json!({ "pullRequestReviewThreadId": thread_id, "body": body });
            let field = "addPullRequestReviewThreadReply";
            let kind = "AddPullRequestReviewThreadReplyInput";
            change(repo, field, kind, input, signal, "comment").await?;
        }
        PullOperation::Resolve {
            thread_id,
            resolved,
        } => {
            let (field, kind) = match resolved {
                true => ("resolveReviewThread", "ResolveReviewThreadInput"),
                false => ("unresolveReviewThread", "UnresolveReviewThreadInput"),
            };
            let input = json!({ "threadId": thread_id });
            change(repo, field, kind, input, signal, "thread").await?;
        }
        PullOperation::Rerun { check } => {
            rerun(repo, snapshot, check.as_deref(), signal).await?;
        }
        operation => {
            if let Some((field, kind)) = simple(operation) {
                let input = json!({ "pullRequestId": id });
                change(repo, field, kind, input, signal, "pullRequest").await?;
            }
        }
    }
    Ok(())
}

/// Does one operation of the card and reads the pull request again.
pub fn act<'a>(
    repo: &'a GitHubRepo,
    action: &'a PullAct,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<PullDetail>> {
    Box::pin(async move {
        let signal = signal.with_timeout(DEADLINE);
        let snapshot = read_pull_snapshot(repo, action.number, &signal).await?;
        apply(repo, action, &snapshot, &signal).await?;
        read_pull(repo, action.number, &signal).await
    })
}
