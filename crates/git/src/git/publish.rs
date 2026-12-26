//! The second half of an action: the push and the pull request.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::{Error, Result};
use fl_proto_services::git::{GitStep, GitUnwritten};

use super::actions::Outcome;
use super::push::{Push, push};
use super::{
    ActionDeps, LineSink, OpenPullInput, RunOptions, must_git, pull_text, selected_remote,
};

pub(super) struct Publish {
    pub cwd: PathBuf,
    pub branch: Option<String>,
    /// The default branch.
    pub base: Option<String>,
    pub remote: Option<String>,
    pub wants_pull: bool,
    pub draft: bool,
}

impl Publish {
    pub(super) async fn run(self, deps: &ActionDeps, outcome: &mut Outcome) -> Result<()> {
        let Publish {
            cwd,
            branch,
            base,
            remote,
            wants_pull,
            draft,
        } = self;
        let options = RunOptions::with_signal(&deps.signal);
        outcome.step = "Push";
        (deps.progress)(GitStep::Push, None);
        let Some(current) = branch else {
            return Err(Error::invalid("Switch to a branch before pushing."));
        };
        let tracking = selected_remote(&cwd, Some(&current), &options).await?;
        let progress = Arc::clone(&deps.progress);
        let on_line: LineSink = Arc::new(move |line| progress(GitStep::Push, Some(line)));
        let input = Push {
            cwd: &cwd,
            branch: current,
            base: base.as_deref(),
            tracking,
            subject: outcome
                .commit
                .as_ref()
                .map(|commit| commit.subject.as_str()),
            sandbox: deps.sandbox.as_ref(),
            options: &options,
            on_line,
        };
        let branch = push(input, &mut outcome.done).await?;
        outcome.pushed = true;
        let Some(base) = base.filter(|_| wants_pull) else {
            return Ok(());
        };
        outcome.step = "Pull request description";
        (deps.progress)(GitStep::Describe, None);
        let mut base_ref = format!("refs/heads/{base}");
        if let Some(remote) = &remote {
            let tracked = format!("refs/remotes/{remote}/{base}");
            let args = ["show-ref", "--verify", "--quiet", &tracked];
            if must_git(&cwd, &args, &options).await.is_ok() {
                base_ref = tracked;
            }
        }
        let text = pull_text(
            &cwd,
            &base,
            &branch,
            &base_ref,
            &deps.generate,
            &deps.signal,
        )
        .await?;
        deps.signal.check()?;
        outcome.step = "Pull request";
        (deps.progress)(GitStep::Pull, None);
        let created = (deps.open_pull)(OpenPullInput {
            cwd,
            base,
            title: text.title,
            body: text.body,
            draft,
        })
        .await?;
        outcome.opened = created.opened;
        if created.opened {
            outcome
                .done
                .push(format!("Opened pull request #{}.", created.pull.number));
            if !text.written {
                outcome.unwritten.push(GitUnwritten::Pull);
                outcome.done.push(
                "The model did not answer, so the pull request text was filled in from the commits."
                    .into(),
            );
            }
        }
        outcome.pull = Some(created.pull);
        Ok(())
    }
}
