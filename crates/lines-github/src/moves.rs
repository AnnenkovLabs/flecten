//! Failing checks and merge conflicts of the person's pull requests.

use std::sync::Arc;

use fl_base::{Result, time};
use fl_lines::GithubPrompt;
use indexmap::IndexMap;

use crate::http::Call;
use crate::hub::Hub;
use crate::merge::Started;
use crate::schemas::{CheckRun, Pull};
use crate::store::thread_key;
use crate::wake::{Event, fence};

/// The last `count` lines of a log.
pub(crate) fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<_> = text.trim_end().split('\n').collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

impl Hub {
    /// A check run on a pull request by the person turned `failure`.
    pub(crate) async fn check_failed(
        self: &Arc<Self>,
        repo: &str,
        number: i64,
        run: &CheckRun,
    ) -> Result<()> {
        let Some(owner) = self.owner(repo) else {
            return Ok(());
        };
        if run.conclusion.as_deref() != Some("failure") || run.slug() == self.app.slug().as_deref()
        {
            return Ok(());
        }
        let key = format!("github:check:{}", run.id);
        let Some(claim) = self.claim(&key) else {
            return Ok(());
        };
        let done = async {
            let mut log = String::new();
            if run.slug() == Some("github-actions") {
                let path = format!("/repos/{repo}/actions/jobs/{}/logs", run.id);
                // The wake still says which check failed.
                if let Ok(reply) = self.request("GET", repo, &path, Call::default()).await {
                    log = last_lines(&reply.text, 60);
                }
            }
            if log.is_empty() {
                log = "No log available.".to_owned();
            }
            let body = format!(
                "## {repo}#{number}\nCheck \"{}\" ended with failure. {}\n\n### Last lines of the log\n{}",
                run.name,
                run.html_url.as_deref().unwrap_or_default(),
                fence(&log)
            );
            let from = format!("{} on {repo}#{number}", run.name);
            let mut event = Event::new(repo, number, from, key.clone(), body, "check failed");
            event.person = true;
            self.wake(&owner.line, event).await
        }
        .await;
        claim.settle(&done);
        done
    }

    /// When the head or base of a pull request by the person moves, a new merge conflict is reported
    /// once.
    pub(crate) async fn conflicted(self: &Arc<Self>, repo: &str, pull: &Pull) -> Result<()> {
        let Some(owner) = self.owner(repo) else {
            return Ok(());
        };
        let number = pull.number;
        let version = format!("{}:{}", pull.head.sha, pull.base.sha);
        let at = thread_key(repo, number);
        if self.app.store.data().heads.get(&at) == Some(&version) {
            return Ok(());
        }
        // GitHub works out mergeability lazily; an unknown answer is asked again on the next poll.
        let state = match pull.mergeable_state.as_deref() {
            None | Some("unknown") => return Ok(()),
            Some(state) => state,
        };
        if state != "dirty" {
            self.app.store.data().heads.insert(at, version);
            return Ok(());
        }
        let key = format!("github:conflict:{repo}#{number}:{version}");
        let Some(claim) = self.claim(&key) else {
            return Ok(());
        };
        let head = format!(
            "## {repo}#{number}: {}\n- Base: {}\n- Head: {}\n- {}: the branch no longer merges cleanly.",
            pull.title,
            pull.base.name,
            pull.head.name,
            time::now_iso()
        );
        let started = self
            .start_merge(&owner.line, &owner.project, repo, pull)
            .await;
        let files = match &started {
            Ok(Some(Started::Clean { .. })) => Vec::new(),
            Ok(Some(Started::Task { files, .. })) => files.clone(),
            _ => self.conflict_files(repo, pull).await.unwrap_or_default(),
        };
        let state = match &started {
            Err(error) => format!(
                "Preparing the merge failed: {} Tell the person.",
                error.message
            ),
            Ok(None) => {
                "The branch comes from a fork, so nothing was prepared. Tell the person.".to_owned()
            }
            Ok(Some(Started::Clean { sha })) => format!(
                "The two branches merged without a textual conflict. The merge commit {} was pushed to {}.",
                fl_base::utf16::head(sha, 10),
                pull.head.name
            ),
            Ok(Some(Started::Task {
                unsettled,
                sandbox_id,
                ..
            })) => {
                let asks = match unsettled.is_empty() {
                    true => String::new(),
                    false => format!(
                        " These files clashed without markers, so the push will ask the person: {}.",
                        unsettled.join("; ")
                    ),
                };
                format!(
                    "A task is resolving it in sandbox {sandbox_id} of project {}, in its own checkout.{asks} Publish it with `github` `push`, project and sandboxId as given here.",
                    owner.project
                )
            }
        };
        let files = match files.is_empty() {
            true => "Not determined.".to_owned(),
            false => files.join("\n"),
        };
        let body = format!("{head}\n\n### Conflicting files\n{}", fence(&files));
        let from = format!("{repo}#{number}");
        let mut event = Event::new(repo, number, from, key, body, "merge conflict");
        event.person = true;
        event.template = Some(GithubPrompt::Conflict);
        event.vars = Some(IndexMap::from([("state".to_owned(), state)]));
        let done = self.wake(&owner.line, event).await;
        if done.is_ok() {
            self.app.store.data().heads.insert(at, version);
        }
        claim.settle(&done);
        done
    }
}
