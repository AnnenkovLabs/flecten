use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use fl_base::Abort;
use fl_checkpoints::CheckpointStore;
use fl_exec::sandbox::{
    NewSandbox, SandboxApply, SandboxFinish, SandboxOwner, SandboxOwnerKind, WorktreeStatus, codes,
    load_sandbox_config, run_setup,
};
use fl_ports::{CheckpointCapture, Checkpoints};

use crate::worktrees::{code, fixture, git, owner, read, simple, write};

#[tokio::test]
async fn work_is_committed_kept_and_applied() {
    let made = simple();
    let manager = &made.manager;
    let record = made.sandbox().await.record;
    let folder = Path::new(&record.path);
    write(
        folder,
        &[("README.md", "hello\nsandbox line\n"), ("new.txt", "new\n")],
    );
    // Not UTF-8: the patch has to carry the bytes of the file.
    fs::write(folder.join("latin.txt"), b"caf\xe9\n").unwrap();

    let done = manager
        .finish(&record.id, "flecten(implement): test")
        .await
        .unwrap();
    let SandboxFinish::Kept { status, .. } = done else {
        panic!("the sandbox is gone");
    };
    let expected = WorktreeStatus {
        dirty: 0,
        commits: 1,
        files: 3,
        insertions: 3,
        deletions: 0,
        ignored: 0,
    };
    assert_eq!(status, expected);
    let subject = git(&made.repo, &["log", "-1", "--format=%s", &record.branch]);
    assert_eq!(subject, "flecten(implement): test");
    let refused = codes::HAS_CHANGES.as_str();
    assert!(!manager.removable(&record.id).await.unwrap());
    assert_eq!(code(manager.remove(&record.id, false).await), refused);
    assert_eq!(read(&made.repo, "README.md"), "hello\n");

    let applied = manager.apply(&record.id).await.unwrap();
    assert_eq!(applied, SandboxApply::Applied { files: 3 });
    assert_eq!(read(&made.repo, "README.md"), "hello\nsandbox line\n");
    assert_eq!(fs::read(made.repo.join("latin.txt")).unwrap(), b"caf\xe9\n");
    // The work arrives as uncommitted changes: the user decides what to commit.
    assert_eq!(git(&made.repo, &["rev-list", "--count", "HEAD"]), "1");
    assert!(manager.list().await[0].record.applied);

    // What is committed after that exists only in the sandbox again.
    write(folder, &[("later.txt", "later\n")]);
    manager.finish(&record.id, "later").await.unwrap();
    assert!(!manager.list().await[0].record.applied);
    assert_eq!(code(manager.remove(&record.id, false).await), refused);
    git(folder, &["reset", "--quiet", "--hard", "HEAD~1"]);
    manager.remove(&record.id, false).await.unwrap();
    assert!(!folder.exists());
    assert_eq!(made.branches(), "");
}

#[tokio::test]
async fn a_patch_that_does_not_fit_changes_nothing() {
    let made = simple();
    let record = made.sandbox().await.record;
    let files = [
        ("README.md", "from the sandbox\n"),
        ("extra.txt", "extra\n"),
    ];
    write(Path::new(&record.path), &files);
    write(&made.repo, &[("README.md", "from the user\n")]);
    let applied = made.manager.apply(&record.id).await.unwrap();
    assert!(matches!(applied, SandboxApply::Conflict { detail } if !detail.is_empty()));
    assert_eq!(read(&made.repo, "README.md"), "from the user\n");
    assert!(!made.repo.join("extra.txt").exists());
    let empty = made.sandbox().await.record;
    let applied = made.manager.apply(&empty.id).await.unwrap();
    assert_eq!(applied, SandboxApply::NoChanges);
    let sent = serde_json::json!({ "applied": false, "reason": "no_changes" });
    assert_eq!(serde_json::to_value(applied).unwrap(), sent);
}

#[tokio::test]
async fn merged_work_may_go_and_force_discards_the_rest() {
    let made = simple();
    let manager = &made.manager;
    let merged = made.sandbox().await.record;
    write(Path::new(&merged.path), &[("merged.txt", "merged\n")]);
    manager.finish(&merged.id, "merged work").await.unwrap();
    git(&made.repo, &["merge", "--quiet", &merged.branch]);
    manager.remove(&merged.id, false).await.unwrap();
    assert_eq!(read(&made.repo, "merged.txt"), "merged\n");

    let draft = made.sandbox().await.record;
    write(Path::new(&draft.path), &[("draft.txt", "draft\n")]);
    let refused = manager.remove(&draft.id, false).await;
    assert_eq!(code(refused), codes::HAS_CHANGES.as_str());
    manager.remove(&draft.id, true).await.unwrap();
    assert!(!Path::new(&draft.path).exists());
    assert_eq!(made.branches(), "");
}

#[tokio::test]
async fn a_branch_of_the_caller_is_moved_only_while_nobody_works_on_it() {
    let made = simple();
    git(&made.repo, &["branch", "topic"]);
    let before = git(&made.repo, &["rev-parse", "topic"]);
    write(&made.repo, &[("second.txt", "second\n")]);
    git(&made.repo, &["add", "--all"]);
    git(&made.repo, &["commit", "--quiet", "-m", "second"]);
    let head = git(&made.repo, &["rev-parse", "HEAD"]);
    let topic = || NewSandbox {
        branch: Some("topic".to_owned()),
        keep_branch: true,
        ..NewSandbox::new(owner(None))
    };

    // A checkout that cannot be made leaves the branch where it was.
    let blocked = NewSandbox {
        id: Some("sb_00000000".to_owned()),
        ..topic()
    };
    write(
        &made.state,
        &[("worktrees/sb_00000000/file", "in the way\n")],
    );
    let failed = made.manager.create(blocked).await;
    assert_eq!(code(failed), codes::GIT_FAILED.as_str());
    assert_eq!(git(&made.repo, &["rev-parse", "topic"]), before);

    let record = made.manager.create(topic()).await.unwrap().record;
    assert_eq!(git(&made.repo, &["rev-parse", "topic"]), head);
    let taken = made.manager.create(topic()).await.unwrap_err();
    assert!(
        taken.message.contains("is checked out in"),
        "{}",
        taken.message
    );
    made.manager.remove(&record.id, false).await.unwrap();
    assert!(git(&made.repo, &["branch"]).contains("topic"));
}

#[tokio::test]
async fn the_include_list_brings_ignored_files_only() {
    let files = [
        (".gitignore", ".env\nsecret.key\nlinked.env\n"),
        (".worktreeinclude", ".env\nlinked.env\nREADME.md\n"),
        ("README.md", "hello\n"),
    ];
    let made = fixture(&files, false);
    write(
        &made.repo,
        &[(".env", "TOKEN=1\n"), ("secret.key", "key\n")],
    );
    std::os::unix::fs::symlink("secret.key", made.repo.join("linked.env")).unwrap();
    let created = made.sandbox().await;
    let folder = Path::new(&created.record.path);
    assert_eq!(created.copied, 1);
    assert_eq!(read(folder, ".env"), "TOKEN=1\n");
    assert!(!folder.join("secret.key").exists() && !folder.join("linked.env").exists());
    // Copied files are ignored there too, so they never reach a commit.
    let done = made
        .manager
        .finish(&created.record.id, "unused")
        .await
        .unwrap();
    assert_eq!(done, SandboxFinish::Removed);
}

#[tokio::test]
async fn an_include_list_over_the_limit_says_how_many_it_left_out() {
    let files = [(".gitignore", "many/\n"), (".worktreeinclude", "many/\n")];
    let made = fixture(&files, false);
    let many = made.repo.join("many");
    fs::create_dir(&many).unwrap();
    for at in 0..2002 {
        fs::write(many.join(at.to_string()), "").unwrap();
    }
    let created = made.sandbox().await;
    assert_eq!((created.copied, created.record.left_out), (2000, 2));
    assert_eq!(made.manager.list().await[0].record.left_out, 2);
}

#[tokio::test]
async fn an_ignored_file_the_agent_wrote_keeps_the_sandbox() {
    let made = fixture(&[(".gitignore", "out/\n")], false);
    let record = made.sandbox().await.record;
    let folder = Path::new(&record.path);
    let store = CheckpointStore::new(folder, None);
    store.init().await.unwrap();
    // A build output: ignored, and no file tool made it.
    write(folder, &[("out/built.js", "built\n")]);
    let built = made.sandbox().await.record;
    write(Path::new(&built.path), &[("out/built.js", "built\n")]);
    let done = made.manager.finish(&built.id, "built").await.unwrap();
    assert_eq!(done, SandboxFinish::Removed);

    let capture = CheckpointCapture {
        paths: vec!["out/report.md".to_owned()],
        label: "write out/report.md".to_owned(),
        tool: "write".to_owned(),
        ..CheckpointCapture::default()
    };
    store.capture(capture, Abort::new()).await.unwrap();
    write(folder, &[("out/report.md", "found\n")]);
    let done = made.manager.finish(&record.id, "report").await.unwrap();
    let SandboxFinish::Kept { status, .. } = done else {
        panic!("the report is gone");
    };
    assert_eq!((status.ignored, status.commits), (1, 0));
    let refused = made.manager.remove(&record.id, false).await;
    assert_eq!(code(refused), codes::HAS_CHANGES.as_str());
    assert_eq!(read(folder, "out/report.md"), "found\n");
}

#[tokio::test]
async fn setup_runs_only_in_a_trusted_project() {
    let setup = r#"{"setup": ["echo $FLECTEN_PORT $PORT > port.txt; echo $((6 * 7)) >&2"]}"#;
    let failing = r#"{"setup": ["echo $((6 * 7)) >&2; exit 3", "touch never"]}"#;
    let settings = ".flecten/sandbox.json";
    let made = fixture(&[("README.md", "hello\n")], true);
    write(&made.repo, &[(settings, setup)]);
    let record = made.sandbox().await.record;
    let expected = format!("{0} {0}\n", record.port);
    assert_eq!(read(&record.path, "port.txt"), expected);
    made.manager.remove(&record.id, true).await.unwrap();

    write(&made.repo, &[(settings, failing)]);
    let error = made
        .manager
        .create(NewSandbox::new(owner(None)))
        .await
        .unwrap_err();
    assert_eq!(error.code, codes::SETUP_FAILED);
    assert!(error.message.ends_with(": 42"), "{}", error.message);
    write(&made.repo, &[(settings, r#"{"setup": "npm ci"}"#)]);
    let result = made.manager.create(NewSandbox::new(owner(None))).await;
    assert_eq!(code(result), codes::INVALID_CONFIG.as_str());
    assert!(made.manager.list().await.is_empty());
    assert_eq!(made.branches(), "");
    assert_eq!(fs::read_dir(made.state.join("ports")).unwrap().count(), 0);

    let untrusted = fixture(&[("README.md", "hello\n")], false);
    write(&untrusted.repo, &[(settings, failing)]);
    assert!(Path::new(&untrusted.sandbox().await.record.path).exists());
}

#[tokio::test]
async fn setup_settings_are_checked() {
    let made = simple();
    let config = |text: &str| {
        write(&made.repo, &[(".flecten/sandbox.json", text)]);
        load_sandbox_config(&made.repo)
    };
    assert_eq!(load_sandbox_config(&made.repo).unwrap(), None);
    let read = config(r#"{"setup": [" npm ci "]}"#).unwrap().unwrap();
    assert_eq!(
        (read.setup, read.setup_timeout_seconds),
        (vec!["npm ci".to_owned()], 300)
    );
    let error = config("{").unwrap_err();
    assert!(error.message.ends_with("sandbox.json is not valid JSON."));
    fs::write(
        made.repo.join(".flecten/sandbox.json"),
        b"{\"setup\": \xff}",
    )
    .unwrap();
    assert!(load_sandbox_config(&made.repo).is_err());
    let error = config(r#"{"setupTimeoutSeconds": 1801}"#).unwrap_err();
    assert!(
        error
            .message
            .contains("sandbox.json: setupTimeoutSeconds: "),
        "{}",
        error.message
    );
    assert!(config(r#"{"setup": [""]}"#).is_err() && config(r#"{"set": []}"#).is_err());
}

#[tokio::test]
async fn setup_ends_in_time_and_leaves_servers_alone() {
    let made = simple();
    let run = |command: &str, limit| {
        let commands = vec![command.to_owned()];
        let cwd = made.repo.clone();
        async move { run_setup(&commands, &cwd, &Default::default(), limit).await }
    };
    let started = Instant::now();
    let result = run("echo begun; sleep 60", Duration::from_millis(200)).await;
    assert!(!result.ok);
    assert_eq!(result.output, "begun\n(stopped: setup time limit reached)");

    // The server holds the pipe open, and the command itself is done.
    let result = run("sleep 5 & echo up", Duration::from_secs(20)).await;
    assert!(result.ok);
    assert_eq!(result.output, "up");
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[tokio::test]
async fn a_second_apply_brings_only_what_is_new() {
    let made = simple();
    let record = made.sandbox().await.record;
    let folder = Path::new(&record.path);
    write(folder, &[("README.md", "one\n")]);
    let applied = made.manager.apply(&record.id).await.unwrap();
    assert!(matches!(applied, SandboxApply::Applied { .. }));
    write(folder, &[("README.md", "one\ntwo\n")]);
    let applied = made.manager.apply(&record.id).await.unwrap();
    assert!(
        matches!(applied, SandboxApply::Applied { .. }),
        "{applied:?}"
    );
    assert_eq!(read(&made.repo, "README.md"), "one\ntwo\n");

    // What the user threw away comes back whole: nothing of it may be left out in silence.
    git(&made.repo, &["checkout", "--quiet", "--", "README.md"]);
    let applied = made.manager.apply(&record.id).await.unwrap();
    assert!(
        matches!(applied, SandboxApply::Applied { .. }),
        "{applied:?}"
    );
    assert_eq!(read(&made.repo, "README.md"), "one\ntwo\n");
}

#[tokio::test]
async fn the_copy_of_a_chat_that_was_deleted_is_not_forgotten() {
    let made = simple();
    let chat = SandboxOwner {
        kind: SandboxOwnerKind::Chat,
        label: "chat".to_owned(),
        session_id: Some("one".to_owned()),
    };
    let record = made
        .manager
        .create(NewSandbox::new(chat))
        .await
        .unwrap()
        .record;
    assert!(made.manager.lost("one").is_none());
    fs::remove_dir_all(&record.path).unwrap();
    assert_eq!(made.manager.reconcile().await.unwrap(), 0);
    assert_eq!(made.manager.lost("one").unwrap().id, record.id);
    made.manager.release("one").unwrap();
    assert!(made.manager.lost("one").is_none());
}
