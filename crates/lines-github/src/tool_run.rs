//! What the `github` tool does once an operation is chosen.

use fl_base::{Error, Result};
use serde_json::{Value, json};

use crate::args::{Args, Operation, need};
use crate::http::Call;
use crate::publish::Publish;
use crate::schemas::{CheckRuns, Label, Pull};
use crate::tool::Turn;
use crate::write::write;
use crate::writing::{Writing, ask};

impl Turn<'_> {
    async fn publish(&self, a: &Args) -> Result<String> {
        let pushing = a.operation == Operation::Push;
        let project = need(a.project.as_deref(), "project")?;
        let repo = self.hub.repo_of_project(self.line, project).await?;
        let sandbox_id = need(a.sandbox_id.as_deref(), "sandboxId")?;
        // A merge the runtime prepared for the person's own pull request needs no approval, unless
        // part of it is a conflict that markers cannot settle.
        let merge = pushing
            .then(|| self.hub.app.store.data().merges.get(sandbox_id).cloned())
            .flatten();
        let op = if pushing { "push" } else { "open_pr" };
        match &merge {
            Some(merge) if !merge.unsettled.is_empty() => {
                let target = format!(
                    "Push the merge of {} into {} in {repo}. These files clashed without markers: {}",
                    merge.base,
                    merge.branch,
                    merge.unsettled.join("; ")
                );
                ask(self.ctx, op, target).await?;
            }
            None if !self.personal(&repo, None, false) => {
                let target = match pushing {
                    true => format!(
                        "Push the finished work to {} in {repo}",
                        a.branch.as_deref().unwrap_or("its branch")
                    ),
                    false => format!(
                        "Open a draft pull request in {repo}: {}",
                        a.title.as_deref().unwrap_or_default()
                    ),
                };
                ask(self.ctx, op, target).await?;
            }
            _ => {}
        }
        let input = Publish {
            project,
            sandbox_id,
            signal: &self.ctx.signal,
        };
        if pushing {
            let branch = match &merge {
                Some(merge) => merge.branch.as_str(),
                None => need(a.branch.as_deref(), "branch")?,
            };
            let done = self.hub.push_to_pull(self.line, input, branch).await?;
            return Ok(format!(
                "Pushed to {branch} of {}#{}. {}",
                done.repo, done.number, done.url
            ));
        }
        let title = need(a.title.as_deref(), "title")?;
        let body = a.body.as_deref().unwrap_or_default();
        let done = self
            .hub
            .open_pull(self.line, input, title, body, a.closes)
            .await?;
        Ok(format!(
            "Opened draft pull request {}#{} on {}. {}",
            done.repo, done.number, done.branch, done.url
        ))
    }

    async fn check_run(&self, repo: &str, a: &Args) -> Result<String> {
        self.may_answer(repo, None)?;
        let name = format!("Flecten: {}", need(a.name.as_deref(), "name")?);
        let sha = need(a.sha.as_deref(), "sha")?;
        let status = need(a.status.as_deref(), "status")?;
        let path = format!(
            "/repos/{repo}/commits/{}/check-runs?check_name={}&per_page=100",
            fl_base::strings::encode_uri_component(sha),
            fl_base::strings::encode_uri_component(&name)
        );
        let slug = self.hub.app.slug();
        let found = self.send("GET", repo, &path, None).await?;
        let mine = found.json::<CheckRuns>()?.and_then(|f| {
            f.check_runs
                .into_iter()
                .find(|c| c.slug() == slug.as_deref())
        });
        let mut body = json!({
            "name": name,
            "head_sha": sha,
            "status": status,
            "output": {
                "title": a.title.as_deref().unwrap_or(&name),
                "summary": a.summary.as_deref().unwrap_or_default(),
            },
        });
        if let Some(conclusion) = a.conclusion.as_deref().filter(|c| !c.is_empty()) {
            body["conclusion"] = conclusion.into();
        }
        let (method, path, done) = match mine {
            Some(run) => (
                "PATCH",
                format!("/repos/{repo}/check-runs/{}", run.id),
                "Updated the check run.",
            ),
            None => (
                "POST",
                format!("/repos/{repo}/check-runs"),
                "Created the check run.",
            ),
        };
        self.send(method, repo, &path, Some(body)).await?;
        Ok(done.to_owned())
    }

    async fn send(
        &self,
        method: &str,
        repo: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<crate::http::Reply> {
        let call = Call {
            body,
            signal: Some(&self.ctx.signal),
            ..Call::default()
        };
        self.hub.request(method, repo, path, call).await
    }

    pub async fn run(&self, a: &Args, raw: &Value, read_only: bool) -> Result<String> {
        let op = a.operation;
        let reads = op.reads(a);
        if !reads && read_only {
            return Err(Error::invalid(
                "A watch only reads. Report what should be done.",
            ));
        }
        self.require(a, raw)?;
        if matches!(op, Operation::Push | Operation::OpenPr) {
            return self.publish(a).await;
        }
        let repo = self.own(a.repo.as_deref()).await?;
        let repo = repo.as_str();
        if reads {
            return self.report(repo, a).await;
        }
        if op.writes() {
            let personal = |number| self.personal(repo, number, false);
            let writing = Writing {
                hub: self.hub,
                repo,
                ctx: self.ctx,
                personal: &personal,
            };
            return write(&writing, a).await;
        }
        if op == Operation::Check {
            return self.check_run(repo, a).await;
        }
        let number = need(a.number, "number")?;
        match op {
            Operation::Reply => {
                self.may_answer(repo, Some(number))?;
                let path = format!("/repos/{repo}/issues/{number}");
                let issue: Option<Value> = self.hub.get(repo, &path).await?;
                let pull = issue.is_some_and(|i| i.get("pull_request").is_some());
                let body = need(a.body.clone(), "body")?;
                let url = self
                    .hub
                    .reply(&self.line.id, repo, number, body, pull)
                    .await?;
                Ok(url.map_or_else(
                    || "Updated your comment.".to_owned(),
                    |url| format!("Posted {url}"),
                ))
            }
            Operation::Describe => {
                let body = need(a.body.as_deref(), "body")?;
                if !self.personal(repo, Some(number), false) {
                    let target = format!("Replace the description of {repo}#{number} with: {body}");
                    ask(self.ctx, "describe", target).await?;
                }
                let path = format!("/repos/{repo}/pulls/{number}");
                self.send("PATCH", repo, &path, Some(json!({ "body": body })))
                    .await?
                    .json::<Pull>()?;
                Ok("Replaced the description.".to_owned())
            }
            _ => self.set_labels(repo, number, a).await,
        }
    }

    async fn set_labels(&self, repo: &str, number: i64, a: &Args) -> Result<String> {
        let labels = a
            .labels
            .clone()
            .ok_or_else(|| Error::invalid("Give labels."))?;
        if !self.personal(repo, Some(number), true) {
            let list = match labels.is_empty() {
                true => "none".to_owned(),
                false => labels.join(", "),
            };
            let target = format!("Set the labels of {repo}#{number} to: {list}");
            ask(self.ctx, "labels", target).await?;
        }
        let path = format!("/repos/{repo}/labels?per_page=100");
        let known: Vec<Label> = self.hub.list(repo, &path).await?;
        let missing: Vec<_> = labels
            .iter()
            .filter(|label| !known.iter().any(|k| k.name == **label))
            .cloned()
            .collect();
        if !missing.is_empty() {
            return Err(Error::invalid(format!(
                "These labels do not exist in {repo}: {}",
                missing.join(", ")
            )));
        }
        let path = format!("/repos/{repo}/issues/{number}/labels");
        self.send("PUT", repo, &path, Some(json!({ "labels": labels })))
            .await?;
        Ok("Set the labels.".to_owned())
    }
}
