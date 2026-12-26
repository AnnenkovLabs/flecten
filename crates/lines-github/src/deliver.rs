//! A verified webhook delivery. The listener has already checked the signature.

use std::sync::Arc;

use fl_base::{Result, time};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::events::LABEL;
use crate::hub::Hub;
use crate::schemas::{CheckRun, Comment, Issue, Label, Numbered, Pull, Repo, User, login};

#[derive(Deserialize)]
struct Commented {
    action: String,
    issue: Option<Numbered>,
    pull_request: Option<Numbered>,
    comment: Comment,
}

#[derive(Deserialize)]
struct Issued {
    action: String,
    issue: Issue,
    sender: User,
    label: Option<Label>,
}

#[derive(Deserialize)]
struct Pulled {
    action: String,
    pull_request: Pull,
    sender: User,
    label: Option<Label>,
}

#[derive(Deserialize)]
struct Checked {
    action: String,
    check_run: CheckRun,
}

/// A payload of another shape is left alone.
fn read<T: DeserializeOwned>(payload: Value) -> Option<T> {
    fl_base::json::from_value(payload).ok()
}

impl Hub {
    pub(crate) async fn deliver(self: &Arc<Self>, id: &str, event: &str, body: &str) -> Result<()> {
        if self.app.slug().is_none() {
            return Ok(());
        }
        let Some(claim) = self.claim(&format!("delivery:{id}")) else {
            return Ok(());
        };
        let done = self.handle(event, body).await;
        claim.settle(&done);
        self.app.store.save().await?;
        done
    }

    async fn handle(self: &Arc<Self>, event: &str, body: &str) -> Result<()> {
        let payload: Value = serde_json::from_str(body)?;
        let Some(repo) = read::<Repo>(payload["repository"].clone()) else {
            return Ok(());
        };
        let repo = repo.full_name;
        self.owners(false).await?;
        match event {
            "issue_comment" | "pull_request_review_comment" => {
                let Some(d) = read::<Commented>(payload) else {
                    return Ok(());
                };
                let target = match event {
                    "issue_comment" => d.issue,
                    _ => d.pull_request,
                };
                if let Some(target) = target.filter(|_| d.action == "created") {
                    self.comment(&repo, target.number, &d.comment).await?;
                }
            }
            "issues" => {
                let Some(d) = read::<Issued>(payload) else {
                    return Ok(());
                };
                if d.action == "opened" {
                    self.opened(&repo, (&d.issue).into(), None).await?;
                } else {
                    self.label_change(&repo, d.issue.number, &d.action, &d.label, &d.sender)
                        .await?;
                }
            }
            "pull_request" => {
                let Some(d) = read::<Pulled>(payload) else {
                    return Ok(());
                };
                let pull = &d.pull_request;
                if d.action == "opened" {
                    self.opened(&repo, pull.into(), Some(pull)).await?;
                }
                self.label_change(&repo, pull.number, &d.action, &d.label, &d.sender)
                    .await?;
                let person = self.app.person();
                if person.as_deref() == Some(login(&pull.user))
                    && ["opened", "synchronize", "reopened"].contains(&d.action.as_str())
                {
                    let path = format!("/repos/{repo}/pulls/{}", pull.number);
                    if let Some(fresh) = self.get::<Pull>(&repo, &path).await? {
                        self.conflicted(&repo, &fresh).await?;
                    }
                }
            }
            "check_run" => {
                let Some(d) = read::<Checked>(payload) else {
                    return Ok(());
                };
                if d.action != "completed" {
                    return Ok(());
                }
                for number in d.check_run.pull_requests.iter().map(|p| p.number) {
                    let path = format!("/repos/{repo}/pulls/{number}");
                    let pull = self.get::<Pull>(&repo, &path).await?;
                    if pull.is_some_and(|p| self.app.person().as_deref() == Some(login(&p.user))) {
                        self.check_failed(&repo, number, &d.check_run).await?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    async fn label_change(
        self: &Arc<Self>,
        repo: &str,
        number: i64,
        action: &str,
        label: &Option<Label>,
        sender: &User,
    ) -> Result<()> {
        if label.as_ref().is_none_or(|label| label.name != LABEL) {
            return Ok(());
        }
        match action {
            "labeled" => {
                // The time of the label itself, so that the poll of the same label is the same event.
                // GitHub delivers once: without that time the label still counts.
                let at = match self.labelled_at(repo, number).await {
                    Ok(Some((_, at))) => at,
                    Ok(None) | Err(_) => time::now_iso(),
                };
                self.labelled(repo, number, &sender.login, &at).await
            }
            "unlabeled" => {
                self.unlabelled(repo, number).await;
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
