//! The buttons of the git panel: commit, push, open a pull request, update, init.

use std::sync::Arc;

use fl_base::git::repository_turn;
use fl_base::redact::redact;
use fl_base::{BoxFuture, Error, Result, task};
use fl_proto_services::git::{
    GitAction, GitCommit, GitHubAccess, GitOperation, GitResult, GitRun, GitSandbox, GitStatus,
    GitStep, GitUnwritten, Pull,
};

use super::exec::chomp;
use super::publish::Publish;
use super::push::{new_branch_name, update};
use super::{
    ActionDeps, CommitInput, GitState, RunOptions, commit_files, commit_message, current_branch,
    git_dirs, must_git, read_git_state, selected_files,
};

struct Request {
    action: GitAction,
    expected_branch: Option<String>,
    message: Option<String>,
    paths: Option<Vec<String>>,
    new_branch: bool,
    draft: bool,
}

/// How far an action came, so that a later failure can say what already happened.
#[derive(Default)]
pub(super) struct Outcome {
    pub done: Vec<String>,
    pub step: &'static str,
    pub unwritten: Vec<GitUnwritten>,
    pub commit: Option<GitCommit>,
    pub created_branch: Option<String>,
    pub pushed: bool,
    pub pull: Option<Pull>,
    pub opened: bool,
}

/// Runs `git.run`. It goes on to its end when the caller stops waiting; the signal stops it.
pub fn run_git_action(request: GitRun, deps: ActionDeps) -> BoxFuture<'static, Result<GitResult>> {
    let GitRun::Run {
        action,
        expected_branch,
        message,
        paths,
        new_branch,
        draft,
        ..
    } = request;
    let request = Request {
        action,
        expected_branch,
        message: message
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty()),
        paths,
        new_branch: new_branch.unwrap_or(false),
        draft: draft.unwrap_or(false),
    };
    task::detached("git action", Box::pin(guarded(request, deps)))
}

async fn guarded(request: Request, deps: ActionDeps) -> Result<GitResult> {
    let options = RunOptions::with_signal(&deps.signal);
    let dirs = git_dirs(&deps.cwd, &options).await;
    let key = dirs.map_or_else(|| deps.cwd.clone(), |dirs| dirs.common);
    let _turn = repository_turn(&key, &deps.signal).await?;
    let branch = current_branch(&deps.cwd, &options).await;
    deps.signal.check()?;
    if branch != request.expected_branch {
        let found = redact(branch.as_deref().unwrap_or("detached HEAD"));
        return Err(Error::invalid(format!(
            "The branch changed to {found}. Check the changes and try again."
        )));
    }
    let mut outcome = Outcome::default();
    match steps(&request, &deps, branch, &mut outcome).await {
        Ok(status) => Ok(result(outcome, status, &deps)),
        Err(error) if outcome.done.is_empty() => Err(error),
        Err(error) => {
            let message = format!(
                "{} {} failed: {}",
                outcome.done.join(" "),
                outcome.step,
                error.message
            );
            Err(Error::new(error.code, message).with_source(error))
        }
    }
}

fn result(outcome: Outcome, mut status: GitStatus, deps: &ActionDeps) -> GitResult {
    status.sandbox = deps.sandbox.as_ref().map(|sandbox| GitSandbox {
        id: sandbox.id.clone(),
        path: deps.cwd.to_string_lossy().into_owned(),
    });
    status.access = match &status.remote {
        Some(remote) if remote.host == "github.com" => GitHubAccess::NoGh,
        Some(_) => GitHubAccess::OtherHost,
        None => GitHubAccess::NoRemote,
    };
    status.pull = outcome.pull.clone();
    GitResult {
        branch: status.branch.clone(),
        created_branch: outcome.created_branch,
        commit: outcome.commit,
        pushed: outcome.pushed,
        pull: outcome.pull,
        opened: outcome.opened,
        unwritten: (!outcome.unwritten.is_empty()).then_some(outcome.unwritten),
        status,
    }
}

async fn steps(
    request: &Request,
    deps: &ActionDeps,
    branch: Option<String>,
    outcome: &mut Outcome,
) -> Result<GitStatus> {
    let options = RunOptions::with_signal(&deps.signal);
    if request.action == GitAction::Init {
        must_git(&deps.cwd, &["init"], &options).await?;
        outcome.done.push("Initialized git repository.".into());
    } else {
        work(request, deps, branch, outcome).await?;
    }
    outcome.step = "Status refresh";
    Ok(read_git_state(&deps.cwd, &RunOptions::default())
        .await?
        .status)
}

async fn work(
    request: &Request,
    deps: &ActionDeps,
    mut branch: Option<String>,
    outcome: &mut Outcome,
) -> Result<()> {
    let options = RunOptions::with_signal(&deps.signal);
    let initial = read_git_state(&deps.cwd, &options).await?;
    let GitState {
        status,
        files,
        top,
        remote,
        upstream,
        incomplete,
        ..
    } = initial;
    let Some(cwd) = top else {
        return Err(Error::invalid("This folder is not a git repository."));
    };
    let action = request.action;
    let wants_pull = matches!(action, GitAction::OpenPull | GitAction::CommitPushPull);
    let wants_commit = matches!(
        action,
        GitAction::Commit | GitAction::CommitPush | GitAction::CommitPushPull
    );
    let wants_push = wants_pull || matches!(action, GitAction::Push | GitAction::CommitPush);
    let base = status.default_branch.clone();
    if wants_pull && !request.new_branch && branch == base {
        return Err(Error::invalid("A pull request needs its own branch."));
    }
    if wants_pull && base.is_none() {
        return Err(Error::invalid("The default branch could not be found."));
    }
    if action == GitAction::Update {
        let Some(upstream) = upstream else {
            return Err(Error::invalid(
                "There is no upstream branch to update from.",
            ));
        };
        outcome.step = "Update";
        update(&cwd, &upstream.remote, &options).await?;
        outcome.done.push("Updated branch.".into());
        return Ok(());
    }
    if wants_commit && incomplete && request.paths.is_none() {
        return Err(Error::invalid(
            "There are too many changes. Select files to commit and try again.",
        ));
    }
    let chosen = match wants_commit {
        true => selected_files(&files, request.paths.as_deref())?,
        false => Vec::new(),
    };
    let finishes = matches!(
        status.operation,
        Some(GitOperation::Merge | GitOperation::CherryPick | GitOperation::Revert)
    );
    let should_commit = wants_commit && (!chosen.is_empty() || finishes || !request.new_branch);
    let mut message = request.message.clone();
    let mut filled_in = false;
    if request.new_branch {
        outcome.step = "Branch creation";
        (deps.progress)(GitStep::Branch, None);
        let has_files = should_commit && !chosen.is_empty();
        let subject = match &message {
            Some(message) => message.clone(),
            None if has_files => {
                let text = commit_message(
                    &cwd,
                    branch.as_deref(),
                    &chosen,
                    None,
                    &deps.generate,
                    &deps.signal,
                )
                .await?;
                filled_in = !text.written;
                message = Some(text.message.clone());
                text.message
            }
            None => {
                let args = ["log", "-1", "--format=%s", "HEAD"];
                chomp(&must_git(&cwd, &args, &options).await?)
                    .trim_end()
                    .to_owned()
            }
        };
        let name = new_branch_name(&cwd, &subject, remote.as_deref(), &options).await?;
        must_git(&cwd, &["switch", "-c", &name], &options).await?;
        outcome
            .done
            .push(format!("Created branch {}.", redact(&name)));
        outcome.created_branch = Some(name.clone());
        if let Some(sandbox) = &deps.sandbox {
            (sandbox.rename)(name.clone()).await?;
        }
        branch = Some(name);
    }
    if should_commit {
        if request.message.is_none() {
            (deps.progress)(GitStep::Message, None);
        }
        let message = match message {
            Some(message) => message,
            None => {
                outcome.step = "Message generation";
                let text = commit_message(
                    &cwd,
                    branch.as_deref(),
                    &chosen,
                    None,
                    &deps.generate,
                    &deps.signal,
                )
                .await?;
                filled_in = !text.written;
                text.message
            }
        };
        (deps.progress)(GitStep::Commit, None);
        outcome.step = "Commit";
        let progress = Arc::clone(&deps.progress);
        let commit = commit_files(CommitInput {
            cwd: &cwd,
            files: &chosen,
            paths: None,
            message: &message,
            signal: deps.signal.clone(),
            on_line: Some(Arc::new(move |line| progress(GitStep::Commit, Some(line)))),
        })
        .await?;
        outcome.done.push(format!(
            "Committed {}.",
            commit.sha.get(..7).unwrap_or(&commit.sha)
        ));
        outcome.commit = Some(commit);
        if filled_in {
            outcome.unwritten.push(GitUnwritten::Commit);
            outcome.done.push(
                "The model did not answer, so the commit message was filled in from the file list."
                    .into(),
            );
        }
    }
    if !wants_push {
        return Ok(());
    }
    let publish = Publish {
        cwd,
        branch,
        base,
        remote,
        wants_pull,
        draft: request.draft,
    };
    publish.run(deps, outcome).await
}
