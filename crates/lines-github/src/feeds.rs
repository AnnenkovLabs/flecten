//! The feeds of one repository.

use crate::poll::{note, number};
use std::sync::Arc;

use fl_base::{Result, strings};
use serde_json::json;

use crate::events::LABEL;
use crate::http::Call;
use crate::hub::Hub;
use crate::schemas::{CheckRuns, Comment, Issue, Pull, login};
use crate::store::thread_key;

impl Hub {
    pub(crate) async fn repo(self: &Arc<Self>, repo: &str) -> Result<()> {
        let ready = self.app.store.data().label_ready.iter().any(|r| r == repo);
        if !ready {
            let token = self.app.repo_token(repo, None).await?;
            let body = json!({
                "name": LABEL, "color": "5ec4e6", "description": "Flecten works on this",
            });
            let call = Call {
                body: Some(body),
                ..Call::default()
            };
            // It may exist already.
            let path = format!("/repos/{repo}/labels");
            let _ = self.app.api.send("POST", &path, &token, call).await;
            self.app.store.data().label_ready.push(repo.to_owned());
        }
        for (name, path) in [
            ("comments", "issues/comments"),
            ("review", "pulls/comments"),
        ] {
            self.comments_feed(repo, name, path).await?;
        }
        self.issues_feed(repo).await?;
        self.labels_feed(repo).await?;
        self.pulls_feed(repo).await
    }

    async fn comments_feed(self: &Arc<Self>, repo: &str, name: &str, path: &str) -> Result<()> {
        let since = self.cursor(repo, name);
        let encoded = strings::encode_uri_component(&since);
        let path = format!("/repos/{repo}/{path}?since={encoded}&per_page=100");
        let Some(feed) = self.pages::<Comment>(repo, name, &path).await? else {
            return Ok(());
        };
        let mut failed = Ok(());
        for item in feed.rows.iter().filter(|c| c.created_at > since) {
            let url = item.issue_url.as_ref().or(item.pull_request_url.as_ref());
            if let Some(number) = number(url.map(String::as_str)) {
                let done = self.comment(repo, number, item).await;
                note(&mut failed, done)?;
            }
            // Past a failure the cursor stays, so that the failed one is read again.
            if failed.is_ok() {
                self.advance(repo, name, &item.created_at);
            }
        }
        if failed.is_ok() {
            self.keep(feed);
        }
        failed
    }

    async fn issues_feed(self: &Arc<Self>, repo: &str) -> Result<()> {
        let since = self.cursor(repo, "issues");
        let encoded = strings::encode_uri_component(&since);
        let path = format!(
            "/repos/{repo}/issues?state=open&sort=created&direction=asc&since={encoded}&per_page=100"
        );
        let Some(feed) = self.pages::<Issue>(repo, "issues", &path).await? else {
            return Ok(());
        };
        let mut failed = Ok(());
        for item in feed.rows.iter().filter(|i| i.created_at > since) {
            let done = async {
                let pull = match item.pull_request {
                    Some(_) => {
                        let path = format!("/repos/{repo}/pulls/{}", item.number);
                        self.get::<Pull>(repo, &path).await?
                    }
                    None => None,
                };
                self.opened(repo, item.into(), pull.as_ref()).await
            }
            .await;
            note(&mut failed, done)?;
            if failed.is_ok() {
                self.advance(repo, "issues", &item.created_at);
            }
        }
        if failed.is_ok() {
            self.keep(feed);
        }
        failed
    }

    /// Issues that carry the label now against the last poll: new ones wake the line, gone ones stop
    /// its tasks.
    async fn labels_feed(self: &Arc<Self>, repo: &str) -> Result<()> {
        let path = format!("/repos/{repo}/issues?state=open&labels={LABEL}&per_page=100");
        let Some(feed) = self.pages::<Issue>(repo, "labelled", &path).await? else {
            return Ok(());
        };
        let now: Vec<i64> = feed.rows.iter().map(|i| i.number).collect();
        let before = self.app.store.data().labelled.get(repo).cloned();
        if let Some(before) = before {
            let mut failed = Ok(());
            for &n in now.iter().filter(|n| !before.contains(n)) {
                let done = async {
                    match self.labelled_at(repo, n).await? {
                        Some((actor, at)) => self.labelled(repo, n, &actor, &at).await,
                        None => Ok(()),
                    }
                }
                .await;
                note(&mut failed, done)?;
            }
            failed?;
            for &n in before.iter().filter(|n| !now.contains(n)) {
                self.unlabelled(repo, n).await;
            }
        }
        self.app.store.data().labelled.insert(repo.to_owned(), now);
        self.keep(feed);
        Ok(())
    }

    /// Open pull requests: the person's conflicts and failing checks, and the dependency bots'
    /// updates.
    async fn pulls_feed(self: &Arc<Self>, repo: &str) -> Result<()> {
        let person = self.app.person();
        let path = format!("/repos/{repo}/pulls?state=open&per_page=100");
        let list: Vec<Pull> = self.list(repo, &path).await?;
        for item in list
            .iter()
            .filter(|p| person.as_deref() == Some(login(&p.user)))
        {
            let version = format!("{}:{}", item.head.sha, item.base.sha);
            let key = thread_key(repo, item.number);
            if self.app.store.data().heads.get(&key) != Some(&version) {
                let path = format!("/repos/{repo}/pulls/{}", item.number);
                if let Some(detail) = self.get::<Pull>(repo, &path).await? {
                    self.conflicted(repo, &detail).await?;
                }
            }
            let name = format!("checks:{}", item.number);
            let path = format!(
                "/repos/{repo}/commits/{}/check-runs?per_page=100",
                item.head.sha
            );
            if let Some(feed) = self.feed::<CheckRuns>(repo, &name, &path).await? {
                for run in &feed.rows.check_runs {
                    self.check_failed(repo, item.number, run).await?;
                }
                self.keep(feed);
            }
        }
        self.dependencies(repo, &list).await
    }
}
