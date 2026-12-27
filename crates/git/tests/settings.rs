//! What the settings and the state of a repository on disk decide.

use std::time::Duration;

use fl_base::Abort;
use fl_git::git::{RunOptions, default_branch, git_dirs, read_git, run_git_action};
use fl_proto_services::git::GitAction;

use crate::actions::{Repositories, command, deps, git, repositories, write};

#[tokio::test]
async fn pushes_go_where_the_person_says_and_tracking_stays() {
    let Repositories { root, cwd, remote } = &repositories().await;
    let fork = root.join("fork.git");
    std::fs::create_dir(&fork).unwrap();
    git(&fork, &["init", "--bare", "-b", "main"]).await;
    git(cwd, &["remote", "add", "fork", fork.to_str().unwrap()]).await;
    git(cwd, &["config", "remote.pushDefault", "fork"]).await;
    git(cwd, &["switch", "-c", "fix", "origin/main"]).await;
    write(&cwd.join("first.txt"), "fixed\n");
    git(cwd, &["commit", "-am", "Fix"]).await;

    let push = command(GitAction::Push, "fix", false, None);
    run_git_action(push, deps(cwd, true)).await.unwrap();
    let head = git(cwd, &["rev-parse", "HEAD"]).await;
    assert_eq!(git(&fork, &["rev-parse", "fix"]).await, head);
    assert_eq!(git(remote, &["branch", "--list", "fix"]).await, "");
    let tracked = git(cwd, &["config", "branch.fix.remote"]).await;
    assert_eq!(tracked.trim(), "origin");
}

#[tokio::test]
async fn a_renamed_default_branch_wins_over_the_one_of_the_clone() {
    let Repositories { cwd, remote, .. } = &repositories().await;
    git(remote, &["fetch", cwd.to_str().unwrap(), "main:trunk"]).await;
    git(remote, &["symbolic-ref", "HEAD", "refs/heads/trunk"]).await;
    let head = [
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ];
    git(cwd, &head).await;
    let common = git_dirs(cwd, &RunOptions::default()).await.unwrap().common;
    let signal = Abort::new();
    let asked = async {
        loop {
            let found = default_branch(cwd, &common, Some("origin"), &signal);
            if found.await.unwrap().as_deref() == Some("trunk") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), asked)
        .await
        .expect("the answer of the server");
}

#[tokio::test]
async fn a_broken_repository_is_an_error_and_not_the_absence_of_one() {
    let Repositories { cwd, .. } = &repositories().await;
    write(&cwd.join(".git/config"), "[core\n");
    assert!(read_git(cwd).await.is_err());
}
