//! The `flecten` label: put on, it hands an issue to the line; taken off, its tasks stop.

use crate::events::LABEL;
use std::sync::Arc;

use fl_atlas::lines::TaskOperation;
use fl_atlas::lines::TaskRequest;
use fl_base::Result;
use fl_lines::GithubPrompt;
use indexmap::IndexMap;

use crate::hub::Hub;
use crate::schemas::{Issue, IssueEvent};
use crate::wake::{Event, fence, skip};

impl Hub {
    /// When the label was last put on an issue or pull request, and by whom.
    pub(crate) async fn labelled_at(
        &self,
        repo: &str,
        number: i64,
    ) -> Result<Option<(String, String)>> {
        let path = format!("/repos/{repo}/issues/{number}/events?per_page=100");
        let events: Vec<IssueEvent> = self.list(repo, &path).await?;
        Ok(events
            .into_iter()
            .rev()
            .find(|e| e.event == "labeled" && e.label.as_ref().is_some_and(|l| l.name == LABEL))
            .and_then(|e| Some((e.actor?.login, e.created_at))))
    }

    /// The label was applied by `actor`; it hands the issue to the line.
    pub(crate) async fn labelled(
        self: &Arc<Self>,
        repo: &str,
        number: i64,
        actor: &str,
        at: &str,
    ) -> Result<()> {
        let Some(owner) = self.owner(repo) else {
            return Ok(());
        };
        if self.app.bot_login().as_deref() == Some(actor) {
            return Ok(());
        }
        let key = format!("github:label:{repo}#{number}:{at}");
        let Some(claim) = self.claim(&key) else {
            return Ok(());
        };
        let done = async {
            let from = format!("{actor} on {repo}#{number}");
            let Some(level) = self.trust(repo, actor).await? else {
                return skip(&owner.line, &from, &key, "No write access").await;
            };
            let context = self.describe(repo, number, actor).await?;
            let path = format!("/repos/{repo}/issues/{number}");
            let issue: Option<Issue> = self.get(repo, &path).await?;
            let text = issue.as_ref().map_or("", |i| i.body.as_str()).to_owned();
            let body = format!("{context}\n\n### Issue text\n{}", fence(&text));
            let url = issue
                .as_ref()
                .map_or("", |i| i.html_url.as_str())
                .to_owned();
            let title = issue.map_or_else(|| from.clone(), |i| i.title);
            let mut event =
                Event::new(repo, number, from, key.clone(), body, "issue handed to you");
            event.trust = level;
            event.person = self.app.person().as_deref() == Some(actor);
            event.reply = true;
            event.thread = Some((url, text, title));
            event.template = Some(GithubPrompt::Issue);
            event.vars = Some(IndexMap::from([("actor".to_owned(), actor.to_owned())]));
            self.wake(&owner.line, event).await
        }
        .await;
        claim.settle(&done);
        done
    }

    /// The label was removed: the line's tasks for that thread stop.
    pub(crate) async fn unlabelled(&self, repo: &str, number: i64) {
        let Some(owner) = self.owner(repo) else {
            return;
        };
        let bound: Vec<String> = self
            .app
            .store
            .data()
            .binds
            .iter()
            .filter(|(_, bind)| bind.repo == repo && bind.number == number)
            .map(|(key, _)| key.clone())
            .collect();
        for key in bound {
            let Some((project, session)) = key.rsplit_once('/') else {
                continue;
            };
            let request = TaskRequest {
                operation: TaskOperation::Stop,
                project: Some(project.to_owned()),
                session_id: Some(session.to_owned()),
                sandbox_id: None,
                text: None,
                all: None,
                approval_id: None,
                question_id: None,
                answers: None,
                decision: None,
                feedback: None,
            };
            // A task that already ended refuses; the others still stop.
            let _ = owner
                .line
                .tasks
                .perform(request, &owner.line.signal, false)
                .await;
        }
    }
}
