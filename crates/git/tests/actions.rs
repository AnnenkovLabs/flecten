use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, Error, Result};
use fl_git::git::{
    ActionDeps, CommitInput, RunOptions, SandboxBranch, commit_files, default_branch, git_dirs,
    must_git, read_git, repository_of, run_git_action, switch_branch,
};
use fl_ports::PullCreated;
use fl_proto_services::git::{GitAction, GitRun, GitUnwritten, Pull};

pub async fn git(cwd: &Path, args: &[&str]) -> String {
    must_git(cwd, args, &RunOptions::default())
        .await
        .expect("git")
}

pub async fn identity(cwd: &Path) {
    git(cwd, &["config", "user.name", "Flecten Test"]).await;
    git(cwd, &["config", "user.email", "test@example.com"]).await;
    git(cwd, &["config", "commit.gpgsign", "false"]).await;
    let hooks = cwd.join("hooks");
    git(cwd, &["config", "core.hooksPath", hooks.to_str().unwrap()]).await;
}

pub fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn hook(cwd: &Path, name: &str, script: &str) {
    let path = cwd.join("hooks").join(name);
    std::fs::create_dir_all(cwd.join("hooks")).unwrap();
    write(&path, script);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

pub struct Repositories {
    pub root: TempDir,
    pub cwd: PathBuf,
    pub remote: PathBuf,
}

pub async fn repositories() -> Repositories {
    let root = temp_dir();
    let cwd = root.join("checkout");
    let remote = root.join("remote.git");
    std::fs::create_dir(&cwd).unwrap();
    std::fs::create_dir(&remote).unwrap();
    git(&cwd, &["init", "-b", "main"]).await;
    git(&remote, &["init", "--bare", "-b", "main"]).await;
    identity(&cwd).await;
    write(&cwd.join("first.txt"), "first\n");
    write(&cwd.join("second.txt"), "second\n");
    git(&cwd, &["add", "--", "first.txt", "second.txt"]).await;
    git(&cwd, &["commit", "-m", "Initial commit"]).await;
    git(&cwd, &["remote", "add", "origin", remote.to_str().unwrap()]).await;
    git(&cwd, &["push", "-u", "origin", "main"]).await;
    Repositories { root, cwd, remote }
}

pub fn command(action: GitAction, branch: &str, new_branch: bool, message: Option<&str>) -> GitRun {
    GitRun::Run {
        action_id: "test".into(),
        session_id: None,
        action,
        expected_branch: Some(branch.into()),
        message: message.map(str::to_owned),
        paths: None,
        new_branch: new_branch.then_some(true),
        draft: None,
    }
}

pub fn deps(cwd: &Path, model: bool) -> ActionDeps {
    ActionDeps {
        cwd: cwd.to_owned(),
        signal: Abort::new(),
        progress: Arc::new(|_, _| {}),
        generate: Arc::new(move |_, _, _| {
            Box::pin(async move {
                match model {
                    true => Ok("```\nDescribe the change\n\nReady for review.\n```".to_owned()),
                    false => Err(Error::internal("No model.")),
                }
            })
        }),
        open_pull: Arc::new(|input| {
            Box::pin(async move {
                let pull: Result<Pull> = Ok(serde_json::from_value(serde_json::json!({
                    "repo": "test/repo", "number": 1, "title": input.title,
                    "url": "https://github.com/test/repo/pull/1", "author": "test",
                    "state": "open", "draft": input.draft, "head": "x", "headSha": "1",
                    "base": input.base, "checks": "none", "review": "none", "merge": "clean",
                    "unresolved": 0, "insertions": 1, "deletions": 0, "updatedAt": "now"
                }))?);
                Ok(PullCreated {
                    pull: pull?,
                    opened: true,
                })
            })
        }),
        sandbox: None,
    }
}

pub async fn commit(cwd: &Path, paths: &[&str], message: &str) -> Result<()> {
    let status = read_git(cwd).await?;
    let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
    let input = CommitInput {
        cwd,
        files: &status.files,
        paths: Some(&paths),
        message,
        signal: Abort::new(),
        on_line: None,
    };
    commit_files(input).await.map(drop)
}

#[tokio::test]
async fn commits_chosen_files_and_leaves_the_rest() {
    let Repositories { cwd, .. } = &repositories().await;
    git(cwd, &["mv", "--", "first.txt", "renamed first.txt"]).await;
    write(&cwd.join("second.txt"), "staged second\n");
    git(cwd, &["add", "--", "second.txt"]).await;
    write(&cwd.join("second.txt"), "unstaged second\n");
    let staged = git(cwd, &["diff", "--cached", "--", "second.txt"]).await;
    let unstaged = git(cwd, &["diff", "--", "second.txt"]).await;

    commit(cwd, &["renamed first.txt"], "Rename first file")
        .await
        .unwrap();

    let shown = git(
        cwd,
        &[
            "show",
            "--name-status",
            "--find-renames",
            "--format=",
            "HEAD",
        ],
    )
    .await;
    assert_eq!(shown, "R100\tfirst.txt\trenamed first.txt\n");
    assert_eq!(
        git(cwd, &["diff", "--cached", "--", "second.txt"]).await,
        staged
    );
    assert_eq!(git(cwd, &["diff", "--", "second.txt"]).await, unstaged);
}

#[tokio::test]
async fn a_failing_hook_restores_the_index() {
    let Repositories { cwd, .. } = &repositories().await;
    hook(
        cwd,
        "pre-commit",
        "#!/bin/sh\necho 'Rejected by test hook' >&2\nexit 1\n",
    );
    write(&cwd.join("first.txt"), "changed first\n");
    write(&cwd.join("second.txt"), "staged second\n");
    git(cwd, &["add", "--", "second.txt"]).await;
    let index = std::fs::read(cwd.join(".git/index")).unwrap();

    let error = commit(cwd, &["first.txt"], "Update first file")
        .await
        .unwrap_err();

    assert!(
        error.message.contains("Rejected by test hook"),
        "{}",
        error.message
    );
    assert_eq!(std::fs::read(cwd.join(".git/index")).unwrap(), index);
}

#[tokio::test]
async fn a_file_added_and_removed_does_not_fail_the_commit() {
    let Repositories { cwd, .. } = &repositories().await;
    write(&cwd.join("gone.txt"), "soon gone\n");
    git(cwd, &["add", "--", "gone.txt"]).await;
    std::fs::remove_file(cwd.join("gone.txt")).unwrap();
    std::fs::remove_file(cwd.join("second.txt")).unwrap();

    commit(cwd, &["gone.txt", "second.txt"], "Remove second")
        .await
        .unwrap();

    assert_eq!(git(cwd, &["status", "--porcelain"]).await, "");
}

#[tokio::test]
async fn commits_pushes_and_opens_a_pull_request_on_a_new_branch() {
    let Repositories { cwd, remote, .. } = &repositories().await;
    let main = git(cwd, &["rev-parse", "main"]).await;
    write(&cwd.join("first.txt"), "changed first\n");
    let request = command(
        GitAction::CommitPushPull,
        "main",
        true,
        Some("Update first file"),
    );

    let result = run_git_action(request, deps(cwd, true)).await.unwrap();

    assert_eq!(result.branch.as_deref(), Some("flecten/update-first-file"));
    assert_eq!(result.created_branch, result.branch);
    assert!(result.opened && result.pushed);
    assert_eq!(result.pull.unwrap().title, "Describe the change");
    assert_eq!(git(cwd, &["rev-parse", "main"]).await, main);
    assert_eq!(git(remote, &["rev-parse", "main"]).await, main);
    let pushed = git(remote, &["rev-parse", "flecten/update-first-file"]).await;
    assert_eq!(pushed.trim(), result.commit.unwrap().sha);
}

#[tokio::test]
async fn never_pushes_over_the_branch_that_was_inherited() {
    let Repositories { cwd, remote, .. } = &repositories().await;
    let main = git(remote, &["rev-parse", "main"]).await;
    git(cwd, &["switch", "-c", "feature", "--track", "origin/main"]).await;
    write(&cwd.join("first.txt"), "changed first\n");
    git(cwd, &["commit", "-am", "Update first file"]).await;

    let request = command(GitAction::OpenPull, "feature", false, None);
    let result = run_git_action(request, deps(cwd, true)).await.unwrap();

    assert!(result.pushed && result.opened);
    assert_eq!(git(remote, &["rev-parse", "main"]).await, main);
    let head = git(cwd, &["rev-parse", "HEAD"]).await;
    assert_eq!(git(remote, &["rev-parse", "feature"]).await, head);

    // A branch that follows a local one must not move it.
    git(cwd, &["switch", "-c", "local", "--track", "main"]).await;
    write(&cwd.join("second.txt"), "changed second\n");
    git(cwd, &["commit", "-am", "Update second file"]).await;
    let local_main = git(cwd, &["rev-parse", "main"]).await;
    let request = command(GitAction::Push, "local", false, None);
    run_git_action(request, deps(cwd, true)).await.unwrap();
    assert_eq!(git(cwd, &["rev-parse", "main"]).await, local_main);
    let head = git(cwd, &["rev-parse", "HEAD"]).await;
    assert_eq!(git(remote, &["rev-parse", "local"]).await, head);
}

#[tokio::test]
async fn a_moved_branch_stops_the_action_before_any_change() {
    let Repositories { cwd, .. } = &repositories().await;
    git(cwd, &["switch", "-c", "other"]).await;
    write(&cwd.join("first.txt"), "changed first\n");
    let before = git(cwd, &["status", "--porcelain=v2", "--branch"]).await;

    let request = command(GitAction::CommitPushPull, "main", true, None);
    let error = run_git_action(request, deps(cwd, true)).await.unwrap_err();

    assert_eq!(
        error.message,
        "The branch changed to other. Check the changes and try again."
    );
    assert_eq!(
        git(cwd, &["status", "--porcelain=v2", "--branch"]).await,
        before
    );
    assert_eq!(git(cwd, &["branch", "--list", "flecten/*"]).await, "");
}

#[tokio::test]
async fn says_that_the_remote_has_newer_commits() {
    let Repositories { root, cwd, remote } = &repositories().await;
    let other = root.join("other");
    git(
        root,
        &[
            "clone",
            "--",
            remote.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    )
    .await;
    identity(&other).await;
    write(&other.join("first.txt"), "from other checkout\n");
    git(&other, &["commit", "-am", "Remote change"]).await;
    git(&other, &["push"]).await;
    write(&cwd.join("second.txt"), "from original checkout\n");
    git(cwd, &["commit", "-am", "Local change"]).await;

    let request = command(GitAction::Push, "main", false, None);
    let error = run_git_action(request, deps(cwd, true)).await.unwrap_err();

    assert_eq!(
        error.message,
        "The remote branch has newer commits. Update first, then push."
    );
}

#[tokio::test]
async fn a_sandbox_branch_gets_its_name_at_the_first_push() {
    let Repositories { root, cwd, remote } = &repositories().await;
    let sandbox = root.join("worktree");
    let id = "sb_12345678";
    let branch = format!("flecten/{id}");
    git(
        cwd,
        &[
            "worktree",
            "add",
            "-b",
            &branch,
            sandbox.to_str().unwrap(),
            "HEAD",
        ],
    )
    .await;
    write(&sandbox.join("first.txt"), "from worktree\n");
    git(&sandbox, &["commit", "-am", "Improve checkout"]).await;
    let renamed = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&renamed);
    let mut deps = deps(&sandbox, true);
    deps.sandbox = Some(SandboxBranch {
        id: id.into(),
        rename: Arc::new(move |name| {
            seen.lock().unwrap().push(name);
            Box::pin(async { Ok(()) })
        }),
    });

    let result = run_git_action(command(GitAction::Push, &branch, false, None), deps).await;
    let result = result.unwrap();

    assert_eq!(*renamed.lock().unwrap(), ["flecten/improve-checkout"]);
    assert_eq!(result.branch.as_deref(), Some("flecten/improve-checkout"));
    assert!(result.pushed && result.status.has_upstream);
    let head = git(&sandbox, &["rev-parse", "HEAD"]).await;
    assert_eq!(
        git(remote, &["rev-parse", "flecten/improve-checkout"]).await,
        head
    );
}

#[tokio::test]
async fn marks_a_file_that_is_staged_only_in_part() {
    let Repositories { cwd, .. } = &repositories().await;
    write(&cwd.join("first.txt"), "staged\n");
    write(&cwd.join("second.txt"), "staged\n");
    git(cwd, &["add", "--", "first.txt", "second.txt"]).await;
    write(&cwd.join("second.txt"), "changed again\n");

    let status = read_git(cwd).await.unwrap();

    let partial: Vec<_> = status.files.iter().map(|file| file.partial).collect();
    assert_eq!(partial, [false, true]);
}

#[tokio::test]
async fn counts_renames_and_untracked_lines_without_internal_folders() {
    let Repositories { cwd, .. } = &repositories().await;
    git(cwd, &["mv", "--", "first.txt", "renamed file.txt"]).await;
    write(&cwd.join("untracked.txt"), "one\ntwo");
    std::fs::create_dir_all(cwd.join("nested/.flecten")).unwrap();
    write(&cwd.join("nested/.flecten/state"), "ignored\n");

    let status = read_git(cwd).await.unwrap();

    assert_eq!(
        serde_json::to_value(&status.files).unwrap(),
        serde_json::json!([
            { "path": "renamed file.txt", "original": "first.txt", "state": "renamed",
              "insertions": 0, "deletions": 0 },
            { "path": "untracked.txt", "state": "added", "insertions": 2, "deletions": 0 }
        ])
    );
    assert_eq!(
        (status.insertions, status.deletions, status.truncated),
        (2, 0, false)
    );
    assert_eq!(repository_of(cwd).await, None);
}

#[tokio::test]
async fn says_which_texts_were_filled_in_without_the_model() {
    let Repositories { cwd, .. } = &repositories().await;
    write(&cwd.join("first.txt"), "changed first\n");
    let request = command(GitAction::CommitPushPull, "main", true, None);

    let result = run_git_action(request, deps(cwd, false)).await.unwrap();

    assert_eq!(result.commit.unwrap().subject, "Update first.txt");
    assert_eq!(
        result.unwritten,
        Some(vec![GitUnwritten::Commit, GitUnwritten::Pull])
    );
    let branch = result.branch.unwrap();

    write(&cwd.join("second.txt"), "changed second\n");
    let request = command(GitAction::Commit, &branch, false, None);
    let written = run_git_action(request, deps(cwd, true)).await.unwrap();
    assert_eq!(written.unwritten, None);
    assert_eq!(written.commit.unwrap().subject, "Describe the change");

    write(&cwd.join("second.txt"), "changed again\n");
    let missing = cwd.join("missing.git");
    git(
        cwd,
        &["remote", "set-url", "origin", missing.to_str().unwrap()],
    )
    .await;
    let request = command(GitAction::CommitPush, &branch, false, None);
    let error = run_git_action(request, deps(cwd, false)).await.unwrap_err();
    let message = error.message;
    assert!(
        message.contains("the commit message was filled in"),
        "{message}"
    );
    assert!(message.contains(" Push failed: "), "{message}");
}

#[tokio::test]
async fn asks_an_unreachable_remote_again_after_two_minutes() {
    let Repositories { cwd, remote, .. } = &repositories().await;
    git(remote, &["fetch", cwd.to_str().unwrap(), "main:develop"]).await;
    git(remote, &["symbolic-ref", "HEAD", "refs/heads/develop"]).await;
    let common = git_dirs(cwd, &RunOptions::default()).await.unwrap().common;
    let missing = cwd.join("missing.git");
    git(
        cwd,
        &["remote", "set-url", "origin", missing.to_str().unwrap()],
    )
    .await;
    let signal = Abort::new();
    let head = || default_branch(cwd, &common, Some("origin"), &signal);
    assert_eq!(head().await.unwrap().as_deref(), Some("main"));

    git(
        cwd,
        &["remote", "set-url", "origin", remote.to_str().unwrap()],
    )
    .await;
    assert_eq!(head().await.unwrap().as_deref(), Some("main"));
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(120)).await;
    tokio::time::resume();
    assert_eq!(head().await.unwrap().as_deref(), Some("develop"));
}

#[tokio::test]
async fn a_branch_cut_from_a_shared_one_is_pushed_under_its_own_name() {
    let Repositories { cwd, remote, .. } = &repositories().await;
    git(cwd, &["push", "origin", "main:develop"]).await;
    git(cwd, &["switch", "-c", "fix", "origin/develop"]).await;
    write(&cwd.join("first.txt"), "fixed\n");
    git(cwd, &["commit", "-am", "Fix"]).await;
    let shared = git(remote, &["rev-parse", "develop"]).await;
    let push = || {
        run_git_action(
            command(GitAction::Push, "fix", false, None),
            deps(cwd, true),
        )
    };
    push().await.unwrap();
    let head = git(cwd, &["rev-parse", "HEAD"]).await;
    assert_eq!(git(remote, &["rev-parse", "develop"]).await, shared);
    assert_eq!(git(remote, &["rev-parse", "fix"]).await, head);
    // The person said that this branch goes to the other one.
    git(cwd, &["branch", "--set-upstream-to=origin/develop"]).await;
    git(cwd, &["config", "branch.fix.pushRemote", "origin"]).await;
    push().await.unwrap();
    assert_eq!(git(remote, &["rev-parse", "develop"]).await, head);
}

#[tokio::test]
async fn a_switch_keeps_an_ignored_file_of_the_same_name() {
    let Repositories { cwd, .. } = &repositories().await;
    git(cwd, &["switch", "-c", "other"]).await;
    write(&cwd.join("local.cfg"), "theirs\n");
    git(cwd, &["add", "local.cfg"]).await;
    git(cwd, &["commit", "-m", "Track it"]).await;
    git(cwd, &["switch", "main"]).await;
    write(&cwd.join(".git/info/exclude"), "local.cfg\n");
    write(&cwd.join("local.cfg"), "mine\n");
    assert!(switch_branch(cwd, "other", false, None).await.is_err());
    let kept = std::fs::read_to_string(cwd.join("local.cfg")).unwrap();
    assert_eq!(kept, "mine\n");
}
