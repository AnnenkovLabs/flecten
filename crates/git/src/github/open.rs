//! Opening a pull request.

use std::path::PathBuf;

use fl_base::{Abort, BoxFuture, Result};
use fl_ports::{GitHubRepo, PullCreated};
use serde_json::{Value, json};

use super::api::{FailureKind, failure, graphql, unexpected};
use super::queries::{REPOSITORY_ID, mutation};
use super::read::{pull_of_branch, read_pull, variables};
use super::write::DEADLINE;

/// A pull request to open from a pushed branch.
#[derive(Debug, Clone)]
pub struct OpenPullOptions {
    pub cwd: PathBuf,
    pub repo: GitHubRepo,
    pub head: String,
    pub base: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
}

async fn repository_id(repo: &GitHubRepo, signal: &Abort) -> Result<String> {
    let data: Value = graphql(
        &repo.cwd,
        &repo.host,
        REPOSITORY_ID,
        variables(repo),
        signal,
    )
    .await?;
    if data["repository"].is_null() {
        return Err(failure(
            FailureKind::NotFound,
            "GitHub repository not found.",
        ));
    }
    data["repository"]["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(unexpected)
}

/// Opens a pull request, or returns the open one of the branch.
pub fn open_pull<'a>(
    input: OpenPullOptions,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<PullCreated>> {
    Box::pin(async move {
        let signal = signal.with_timeout(DEADLINE);
        let repo = GitHubRepo {
            cwd: input.cwd.clone(),
            ..input.repo
        };
        let head_repo = repo.head_repo.clone().unwrap_or_else(|| repo.repo.clone());
        let head_owner = head_repo.split('/').next().unwrap_or_default();
        let existing = pull_of_branch(&repo, &input.head, head_owner, &signal, true).await?;
        if let Some(pull) = existing {
            return Ok(PullCreated {
                pull,
                opened: false,
            });
        }
        let fork = head_repo.to_lowercase() != repo.repo.to_lowercase();
        let head = GitHubRepo {
            repo: head_repo.clone(),
            ..repo.clone()
        };
        let head_id = async {
            match fork {
                true => repository_id(&head, &signal).await.map(Some),
                false => Ok(None),
            }
        };
        let (base_id, head_id) = tokio::try_join!(repository_id(&repo, &signal), head_id)?;
        let mut fields = json!({
            "repositoryId": base_id,
            "baseRefName": input.base,
            "headRefName": match fork {
                true => format!("{head_owner}:{}", input.head),
                false => input.head.clone(),
            },
            "title": input.title,
            "body": input.body,
            "draft": input.draft,
        });
        if let Some(head_id) = head_id {
            fields["headRepositoryId"] = head_id.into();
        }
        let query = mutation(
            "createPullRequest",
            "CreatePullRequestInput",
            "pullRequest { number }",
        );
        let data: Value = graphql(
            &repo.cwd,
            &repo.host,
            &query,
            json!({ "input": fields }),
            &signal,
        )
        .await?;
        let number = data["createPullRequest"]["pullRequest"]["number"]
            .as_u64()
            .filter(|number| *number > 0)
            .ok_or_else(unexpected)?;
        let pull = read_pull(&repo, number, &signal).await?.pull;
        Ok(PullCreated { pull, opened: true })
    })
}
