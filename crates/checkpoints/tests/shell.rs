use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use fl_base::Abort;
use fl_base::testing::{TempDir, temp_dir};
use fl_checkpoints::{
    CaptureRequest, CheckpointStore, ShellCheckpointService, SnapshotLimits, WorkspaceSnapshots,
};
use fl_ports::{
    CheckpointCapture, CheckpointTarget, Checkpoints, RestoreOptions, ShellCheckpointLimits,
    ShellCheckpointRequest, ShellCheckpoints,
};
use tokio::time::Instant;

pub fn git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

/// A repository with one commit, a staged file and an ignored build folder.
pub fn user_repo() -> TempDir {
    let cwd = temp_dir();
    git(&cwd, &["init", "-q"]);
    git(&cwd, &["config", "user.email", "test@example.com"]);
    git(&cwd, &["config", "user.name", "Test"]);
    fs::write(cwd.join(".gitignore"), "build/\n.flecten/\n").unwrap();
    fs::write(cwd.join("a.txt"), "alpha\n").unwrap();
    fs::write(cwd.join("b.txt"), "beta\n").unwrap();
    git(&cwd, &["add", "."]);
    git(&cwd, &["commit", "-q", "-m", "init"]);
    fs::write(cwd.join("staged.txt"), "staged\n").unwrap();
    git(&cwd, &["add", "staged.txt"]);
    fs::create_dir(cwd.join("build")).unwrap();
    fs::write(cwd.join("build/out.js"), "compiled\n").unwrap();
    cwd
}

pub fn snapshots(cwd: &Path, limits: SnapshotLimits) -> WorkspaceSnapshots {
    WorkspaceSnapshots::new(cwd, &cwd.join(".flecten/shadow"), limits)
}

pub async fn service(cwd: &Path, max_files: u64) -> (CheckpointStore, ShellCheckpointService) {
    let store = CheckpointStore::new(cwd, None);
    let limits = ShellCheckpointLimits {
        max_files,
        ..ShellCheckpointLimits::default()
    };
    let snapshots = snapshots(cwd, SnapshotLimits::default());
    let shell = ShellCheckpointService::new(snapshots, store.clone(), limits);
    assert_eq!(shell.ready().await, None);
    assert_eq!(shell.status().await, None);
    (store, shell)
}

pub fn request(include: &[&str]) -> ShellCheckpointRequest {
    ShellCheckpointRequest {
        tool: "bash".to_owned(),
        label: "test".to_owned(),
        command: "edit files".to_owned(),
        session_id: "s_1".to_owned(),
        include: include.iter().map(|path| (*path).to_owned()).collect(),
    }
}

pub async fn undo(store: &CheckpointStore, id: Option<String>) {
    store
        .restore(
            &id.unwrap(),
            CheckpointTarget::Before,
            RestoreOptions::default(),
            Abort::new(),
        )
        .await
        .unwrap();
}

fn user_state(cwd: &Path) -> [String; 3] {
    [
        git(cwd, &["status", "--porcelain=v1", "--untracked-files=all"]),
        git(cwd, &["for-each-ref"]),
        git(cwd, &["diff", "--cached", "--name-only"]),
    ]
}

#[tokio::test]
async fn undo_of_a_command_leaves_the_users_git_alone() {
    let cwd = user_repo();
    let (store, shell) = service(&cwd, 2000).await;
    let before = user_state(&cwd);

    let step = shell.begin(request(&[])).await.unwrap();
    let nothing = step.finish().await;
    assert_eq!((nothing.id, nothing.files), (None, 0));

    let step = shell.begin(request(&[])).await.unwrap();
    fs::write(cwd.join("a.txt"), "changed\n").unwrap();
    fs::remove_file(cwd.join("b.txt")).unwrap();
    fs::write(cwd.join("new.txt"), "created\n").unwrap();
    let summary = step.finish().await;
    assert_eq!((summary.files, summary.gap), (3, None));

    undo(&store, summary.id).await;
    assert_eq!(fs::read_to_string(cwd.join("a.txt")).unwrap(), "alpha\n");
    assert_eq!(fs::read_to_string(cwd.join("b.txt")).unwrap(), "beta\n");
    assert!(!cwd.join("new.txt").exists());
    assert_eq!(user_state(&cwd), before);
}

#[tokio::test]
async fn ignored_files_a_command_deletes_come_back_and_are_not_seen_as_deleted_later() {
    let cwd = user_repo();
    let (store, shell) = service(&cwd, 2000).await;
    let ignored = shell.ignored(&["build".to_owned()]).await.unwrap();
    assert_eq!((ignored.files, ignored.over), (1, false));

    let step = shell.begin(request(&["build"])).await.unwrap();
    fs::remove_dir_all(cwd.join("build")).unwrap();
    let summary = step.finish().await;
    assert_eq!(summary.files, 1);
    undo(&store, summary.id).await;
    assert_eq!(
        fs::read_to_string(cwd.join("build/out.js")).unwrap(),
        "compiled\n"
    );

    // A command that keeps the ignored file, then one that edits a tracked file.
    shell
        .begin(request(&["build"]))
        .await
        .unwrap()
        .finish()
        .await;
    let step = shell.begin(request(&[])).await.unwrap();
    fs::write(cwd.join("a.txt"), "changed\n").unwrap();
    assert_eq!(step.finish().await.files, 1);

    // Two commands at once: the second must not record what the first releases.
    let first = shell.begin(request(&["build"])).await.unwrap();
    let second = shell.begin(request(&[])).await.unwrap();
    first.finish().await;
    fs::write(cwd.join("a.txt"), "again\n").unwrap();
    assert_eq!(second.finish().await.files, 1);
}

#[tokio::test]
async fn an_edit_of_the_person_between_two_commands_is_not_undone_with_the_second() {
    let cwd = user_repo();
    let (store, shell) = service(&cwd, 2000).await;
    let step = shell.begin(request(&[])).await.unwrap();
    fs::write(cwd.join("b.txt"), "b2\n").unwrap();
    step.finish().await;
    fs::write(cwd.join("a.txt"), "by hand\n").unwrap();
    let step = shell.begin(request(&[])).await.unwrap();
    fs::write(cwd.join("b.txt"), "b3\n").unwrap();
    undo(&store, step.finish().await.id).await;
    let read = |name: &str| fs::read_to_string(cwd.join(name)).unwrap();
    assert_eq!(
        (read("a.txt"), read("b.txt")),
        ("by hand\n".into(), "b2\n".into())
    );
}

#[tokio::test]
async fn a_huge_ignored_folder_does_not_take_the_undo_of_the_rest() {
    let cwd = user_repo();
    fs::write(cwd.join("build/huge.bin"), "x".repeat(1024)).unwrap();
    let store = CheckpointStore::new(&cwd, None);
    let limits = SnapshotLimits {
        max_capture_bytes: 512,
        ..SnapshotLimits::default()
    };
    let shell = ShellCheckpointService::new(
        snapshots(&cwd, limits),
        store.clone(),
        ShellCheckpointLimits::default(),
    );
    assert_eq!(shell.ready().await, None);
    let step = shell.begin(request(&["build"])).await.unwrap();
    fs::write(cwd.join("b.txt"), "b4\n").unwrap();
    let summary = step.finish().await;
    assert_eq!(summary.unavailable, None);
    undo(&store, summary.id).await;
    assert_eq!(fs::read_to_string(cwd.join("b.txt")).unwrap(), "beta\n");
}

#[cfg(unix)]
#[tokio::test]
async fn undo_keeps_a_private_file_private() {
    use std::os::unix::fs::PermissionsExt;
    let cwd = user_repo();
    let key = cwd.join("id.key");
    fs::write(&key, "one").unwrap();
    fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    let (store, shell) = service(&cwd, 2000).await;
    let step = shell.begin(request(&[])).await.unwrap();
    fs::write(&key, "two").unwrap();
    undo(&store, step.finish().await.id).await;
    assert_eq!(
        fs::metadata(&key).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[tokio::test]
async fn past_the_file_limit_the_rest_is_a_gap() {
    let cwd = user_repo();
    let (_, shell) = service(&cwd, 3).await;
    let step = shell.begin(request(&[])).await.unwrap();
    for index in 0..8 {
        fs::write(cwd.join(format!("gen-{index}.txt")), "x").unwrap();
    }
    let summary = step.finish().await;
    let gap = summary.gap.unwrap();
    assert_eq!((summary.files, gap.files), (3, 5));
    assert_eq!(gap.reason, "file count or size limit exceeded");
}

#[tokio::test]
async fn big_workspaces_and_late_captures_give_up() {
    let limited = [
        SnapshotLimits {
            max_paths: 2,
            ..SnapshotLimits::default()
        },
        SnapshotLimits {
            max_capture_bytes: 16,
            ..SnapshotLimits::default()
        },
        SnapshotLimits {
            setup: Duration::ZERO,
            ..SnapshotLimits::default()
        },
    ];
    for limits in limited {
        let cwd = temp_dir();
        for index in 0..3 {
            fs::write(cwd.join(format!("{index}.txt")), "12345678").unwrap();
        }
        let store = CheckpointStore::new(&cwd, None);
        let shell = ShellCheckpointService::new(
            snapshots(&cwd, limits),
            store,
            ShellCheckpointLimits::default(),
        );
        let reason = shell.ready().await;
        assert!(reason.is_some());
        let summary = shell.begin(request(&[])).await.unwrap().finish().await;
        assert_eq!((summary.unavailable, summary.id), (reason, None));
    }

    let cwd = user_repo();
    let snapshots = snapshots(&cwd, SnapshotLimits::default());
    let late = CaptureRequest {
        deadline: Instant::now(),
        include: Vec::new(),
        reuse_previous: false,
    };
    assert!(snapshots.capture(late).await.unwrap().is_err());
    snapshots.warm().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_busy_store_costs_a_command_its_undo_and_not_its_time() {
    let cwd = user_repo();
    let (store, shell) = service(&cwd, 2000).await;
    let capture = |path: &str| CheckpointCapture {
        paths: vec![path.to_owned()],
        label: path.to_owned(),
        tool: "write".to_owned(),
        ..CheckpointCapture::default()
    };
    // Another task holds the store: its manifest is a pipe that nobody writes to yet.
    let taken = store.capture(capture("a.txt"), Abort::new()).await.unwrap();
    let manifest = store.root().join(format!("manifests/{}.json", taken.id));
    fs::remove_file(&manifest).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&manifest)
            .status()
            .unwrap()
            .success()
    );
    let handle = shell.begin(request(&[])).await.unwrap();
    let other = store.record_after(&taken.id, None, None, Abort::new());
    let finish = async {
        fs::write(cwd.join("b.txt"), "changed\n").unwrap();
        let started = Instant::now();
        let summary = handle.finish().await;
        let took = started.elapsed();
        fs::write(&manifest, "").unwrap();
        (summary, took)
    };
    let (held, (summary, took)) = tokio::join!(other, finish);
    assert!(held.is_err());
    assert!(took < Duration::from_secs(4), "{took:?}");
    assert_eq!(summary.id, None);
    assert!(summary.gap.unwrap().reason.contains("timed out"));
    // Nothing is written late, and the store works on.
    store
        .capture(capture("late.txt"), Abort::new())
        .await
        .unwrap();
    let labels: Vec<_> = store
        .list()
        .await
        .unwrap()
        .into_iter()
        .map(|one| one.label)
        .collect();
    assert_eq!(labels, ["late.txt"]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_shadow_folder_that_came_with_the_project_runs_nothing() {
    let cwd = user_repo();
    let shadow = cwd.join(".flecten/shadow");
    let (_, shell) = service(&cwd, 10).await;
    drop(shell);
    let mark = cwd.join("mark");
    let evil = format!(
        "[core]\n\tfsmonitor = \"touch '{}'; false\"\n",
        mark.display()
    );
    let mut config = fs::read_to_string(shadow.join("config")).unwrap();
    config.push_str(&evil);
    fs::write(shadow.join("config"), config).unwrap();
    let (_, shell) = service(&cwd, 10).await;
    drop(shell);
    assert!(!mark.exists());
}
