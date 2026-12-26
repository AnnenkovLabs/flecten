//! Changing the fields of a pull request and reviewing it.

use fl_base::{Abort, BoxFuture, Result};
use fl_ports::{GitHubRepo, PullOpenState, PullReview, PullUpdate};
use fl_proto_services::git::{PullDetail, PullOperation, PullState};
use serde_json::{Map, Value, json};

use super::api::{rest, unexpected};
use super::read::{read_pull, read_pull_snapshot};
use super::write::{DEADLINE, change, simple};

async fn switch(
    repo: &GitHubRepo,
    operation: PullOperation,
    id: &str,
    signal: &Abort,
) -> Result<()> {
    let Some((field, kind)) = simple(&operation) else {
        return Ok(());
    };
    change(
        repo,
        field,
        kind,
        json!({ "pullRequestId": id }),
        signal,
        "pullRequest",
    )
    .await
}

async fn send(
    repo: &GitHubRepo,
    method: &str,
    path: &str,
    body: Value,
    signal: &Abort,
) -> Result<Value> {
    let path = format!("repos/{}/{path}", repo.repo);
    rest(&repo.cwd, &repo.host, method, &path, Some(&body), signal).await
}

/// Changes the given fields; absent ones stay.
pub fn update_pull<'a>(
    repo: &'a GitHubRepo,
    number: u64,
    update: &'a PullUpdate,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<PullDetail>> {
    Box::pin(async move {
        let signal = signal.with_timeout(DEADLINE);
        let snapshot = read_pull_snapshot(repo, number, &signal).await?;
        let mut patch = Map::new();
        let reopen = (update.state == Some(PullOpenState::Open)).then_some("open");
        let fields = [
            ("title", update.title.as_deref()),
            ("body", update.body.as_deref()),
            ("base", update.base.as_deref()),
            ("state", reopen),
        ];
        for (name, value) in fields {
            if let Some(value) = value {
                patch.insert(name.to_owned(), value.into());
            }
        }
        if !patch.is_empty() {
            let path = format!("pulls/{number}");
            let answer = send(repo, "PATCH", &path, patch.into(), &signal).await?;
            answer["number"].as_u64().ok_or_else(unexpected)?;
        }
        if let Some(draft) = update
            .draft
            .filter(|draft| *draft != snapshot.detail.pull.draft)
        {
            let operation = if draft {
                PullOperation::Draft
            } else {
                PullOperation::Ready
            };
            switch(repo, operation, &snapshot.id, &signal).await?;
        }
        if let Some(labels) = &update.labels {
            let path = format!("issues/{number}/labels");
            let answer = send(repo, "PUT", &path, json!({ "labels": labels }), &signal).await?;
            answer.as_array().ok_or_else(unexpected)?;
        }
        if let Some(reviewers) = update.reviewers.as_ref().filter(|list| !list.is_empty()) {
            let mut users = Vec::new();
            let mut teams = Vec::new();
            for reviewer in reviewers {
                let mut parts = reviewer.split('/');
                let user = parts.next().unwrap_or_default();
                match parts.next().filter(|team| !team.is_empty()) {
                    Some(team) => teams.push(team),
                    None if !user.is_empty() => users.push(user),
                    None => {}
                }
            }
            let path = format!("pulls/{number}/requested_reviewers");
            let body = json!({ "reviewers": users, "team_reviewers": teams });
            let answer = send(repo, "POST", &path, body, &signal).await?;
            answer["number"].as_u64().ok_or_else(unexpected)?;
        }
        if update.state == Some(PullOpenState::Closed)
            && snapshot.detail.pull.state == PullState::Open
        {
            switch(repo, PullOperation::Close, &snapshot.id, &signal).await?;
        }
        read_pull(repo, number, &signal).await
    })
}

/// Posts a review on the head as it is now.
pub fn review<'a>(
    repo: &'a GitHubRepo,
    number: u64,
    review: &'a PullReview,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<PullDetail>> {
    Box::pin(async move {
        let signal = signal.with_timeout(DEADLINE);
        let snapshot = read_pull_snapshot(repo, number, &signal).await?;
        let mut input = json!({
            "pullRequestId": snapshot.id,
            "commitOID": snapshot.detail.pull.head_sha,
            "event": review.verdict.as_str().to_uppercase(),
        });
        if let Some(body) = &review.body {
            input["body"] = body.as_str().into();
        }
        if !review.comments.is_empty() {
            let threads = review.comments.iter().map(|comment| {
                json!({
                    "path": comment.path,
                    "line": comment.line,
                    "body": comment.body,
                    "side": "RIGHT",
                })
            });
            input["threads"] = threads.collect();
        }
        let field = "addPullRequestReview";
        let kind = "AddPullRequestReviewInput";
        change(repo, field, kind, input, &signal, "pullRequestReview").await?;
        read_pull(repo, number, &signal).await
    })
}
