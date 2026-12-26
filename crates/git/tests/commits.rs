use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_git::git::{CommitInput, commit_files, read_git, run_git_action};
use fl_proto_services::git::{GitAction, GitStep};

use crate::actions::{command, commit, deps, git, identity, repositories, write};

#[tokio::test]
async fn a_file_that_became_a_folder_is_committed_with_the_rest() {
    let repositories = repositories().await;
    let cwd = &repositories.cwd;
    std::fs::remove_file(cwd.join("first.txt")).unwrap();
    std::fs::create_dir(cwd.join("first.txt")).unwrap();
    write(&cwd.join("first.txt/inside"), "inside\n");
    let status = read_git(cwd).await.unwrap();
    let input = CommitInput {
        cwd,
        files: &status.files,
        paths: None,
        message: "Everything",
        signal: Abort::new(),
        on_line: None,
    };
    commit_files(input).await.unwrap();
    assert_eq!(git(cwd, &["status", "--porcelain"]).await, "");
    assert_eq!(
        git(cwd, &["ls-files"]).await,
        "first.txt/inside\nsecond.txt\n"
    );
}

#[tokio::test]
async fn a_repository_inside_the_folder_is_not_left_out_unnoticed() {
    let repositories = repositories().await;
    let cwd = &repositories.cwd;
    let inner = cwd.join("inner");
    std::fs::create_dir(&inner).unwrap();
    git(&inner, &["init", "-b", "main"]).await;
    identity(&inner).await;
    git(&inner, &["commit", "--allow-empty", "-m", "Inner"]).await;
    commit(cwd, &["inner/"], "Add the inner one").await.unwrap();
    let tree = git(cwd, &["ls-tree", "HEAD", "inner"]).await;
    assert!(tree.starts_with("160000 commit "), "{tree}");
}

// The file system of macOS takes no such name.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_name_that_cannot_be_read_fails_the_commit_and_keeps_the_index() {
    use std::os::unix::ffi::OsStrExt;
    let repositories = repositories().await;
    let cwd = &repositories.cwd;
    std::fs::write(
        cwd.join(std::ffi::OsStr::from_bytes(b"caf\xe9.txt")),
        "latin\n",
    )
    .unwrap();
    write(&cwd.join("second.txt"), "changed\n");
    let paths = ["caf\u{fffd}.txt", "second.txt"];
    let error = commit(cwd, &paths, "Both").await.unwrap_err();
    assert!(error.message.contains("did not match any file"), "{error}");
    assert_eq!(git(cwd, &["diff", "--cached", "--name-only"]).await, "");
    assert_eq!(git(cwd, &["log", "--format=%s"]).await, "Initial commit\n");
}

#[tokio::test]
async fn a_message_written_for_a_new_branch_is_still_shown_as_a_step() {
    let repositories = repositories().await;
    let cwd = &repositories.cwd;
    write(&cwd.join("first.txt"), "changed first\n");
    let steps = Arc::new(Mutex::new(Vec::new()));
    let mut deps = deps(cwd, true);
    let seen = Arc::clone(&steps);
    deps.progress = Arc::new(move |step, line| {
        if line.is_none() {
            seen.lock().unwrap().push(step);
        }
    });

    let request = command(GitAction::Commit, "main", true, None);
    run_git_action(request, deps).await.unwrap();

    let expected = [GitStep::Branch, GitStep::Message, GitStep::Commit];
    assert_eq!(*steps.lock().unwrap(), expected);
}
