use std::fs;
use std::path::Path;
use std::time::Duration;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_checkpoints::{CheckpointStore, SnapshotLimits};
use fl_ports::{CheckpointTarget, Checkpoints, RestoreOptions, ShellCheckpoints};

use crate::shell::{git, request, service, snapshots, undo, user_repo};

/// What `change` does while a command runs, and the undo of that command.
async fn undone(
    cwd: &Path,
    include: &[&str],
    change: impl FnOnce(&CheckpointStore),
) -> CheckpointStore {
    let (store, shell) = service(cwd, 100).await;
    // Files made by the test are older than the command.
    tokio::time::sleep(Duration::from_millis(80)).await;
    let step = shell.begin(request(include)).await.unwrap();
    change(&store);
    let summary = step.finish().await;
    undo(&store, summary.id).await;
    store
}

#[tokio::test]
async fn a_file_that_git_ignored_before_survives_the_undo_of_the_rule() {
    let cwd = user_repo();
    undone(&cwd, &[], |_| {
        fs::write(cwd.join(".gitignore"), ".flecten/\n").unwrap();
    })
    .await;
    assert_eq!(
        fs::read_to_string(cwd.join("build/out.js")).unwrap(),
        "compiled\n"
    );
    assert!(
        fs::read_to_string(cwd.join(".gitignore"))
            .unwrap()
            .contains("build/")
    );
}

#[tokio::test]
async fn undo_works_in_a_repository_inside_and_in_a_submodule() {
    let cwd = user_repo();
    for name in ["inner", "module"] {
        let inner = cwd.join(name);
        fs::create_dir(&inner).unwrap();
        fs::write(inner.join("x.txt"), "x\n").unwrap();
        git(&inner, &["init", "-q"]);
        git(&inner, &["add", "."]);
        let who = ["-c", "user.name=a", "-c", "user.email=a@localhost"];
        git(&inner, &[&who[..], &["commit", "-q", "-m", "x"]].concat());
    }
    git(&cwd, &["add", "module"]);
    undone(&cwd, &[], |_| {
        fs::remove_file(cwd.join("inner/x.txt")).unwrap();
        fs::write(cwd.join("module/x.txt"), "changed\n").unwrap();
    })
    .await;
    assert_eq!(fs::read_to_string(cwd.join("inner/x.txt")).unwrap(), "x\n");
    assert_eq!(fs::read_to_string(cwd.join("module/x.txt")).unwrap(), "x\n");
}

#[tokio::test]
async fn a_large_file_is_named_before_and_counted_after_its_deletion() {
    let cwd = user_repo();
    let large = fs::File::create(cwd.join("large.bin")).unwrap();
    large.set_len(17 * 1024 * 1024).unwrap();
    let (_, shell) = service(&cwd, 100).await;
    let paths = ["large.bin".to_owned()];
    let found = shell.ignored(&paths).await.unwrap();
    assert_eq!(found.unsaved.as_deref(), Some("large.bin"));
    let other = shell.ignored(&["a.txt".to_owned()]).await.unwrap();
    assert_eq!(other.unsaved, None);
    let step = shell.begin(request(&[])).await.unwrap();
    fs::remove_file(cwd.join("large.bin")).unwrap();
    assert_eq!(step.finish().await.gap.unwrap().files, 1);
}

#[tokio::test]
async fn what_others_write_during_a_command_is_not_undone_with_it() {
    let cwd = user_repo();
    undone(&cwd, &[], |store| {
        fs::write(cwd.join("a.txt"), "by the command\n").unwrap();
        fs::write(cwd.join("b.txt"), "by the person\n").unwrap();
        store.note_saved("b.txt", &fl_base::hash::sha256_hex(b"by the person\n"));
    })
    .await;
    assert_eq!(fs::read_to_string(cwd.join("a.txt")).unwrap(), "alpha\n");
    assert_eq!(
        fs::read_to_string(cwd.join("b.txt")).unwrap(),
        "by the person\n"
    );
}

#[tokio::test]
async fn a_forced_rollback_keeps_what_it_overwrites() {
    let cwd = user_repo();
    let (store, shell) = service(&cwd, 100).await;
    let step = shell.begin(request(&[])).await.unwrap();
    fs::write(cwd.join("a.txt"), "by the command\n").unwrap();
    let id = step.finish().await.id.unwrap();
    fs::write(cwd.join("a.txt"), "later\n").unwrap();
    let forced = RestoreOptions {
        force: true,
        ..RestoreOptions::default()
    };
    let before = CheckpointTarget::Before;
    store
        .restore(&id, before, forced, Abort::new())
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(cwd.join("a.txt")).unwrap(), "alpha\n");
    let kept = store
        .list()
        .await
        .unwrap()
        .into_iter()
        .find(|kept| kept.tool == "restore");
    undo(&store, kept.map(|kept| kept.id)).await;
    assert_eq!(fs::read_to_string(cwd.join("a.txt")).unwrap(), "later\n");
}

#[cfg(unix)]
#[tokio::test]
async fn a_deleted_private_file_does_not_come_back_open_to_everyone() {
    use std::os::unix::fs::PermissionsExt;
    let cwd = user_repo();
    let key = cwd.join("id.key");
    fs::write(&key, "one").unwrap();
    fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    undone(&cwd, &[], |_| fs::remove_file(&key).unwrap()).await;
    let mode = fs::metadata(&key).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[tokio::test]
async fn undo_works_with_sha_256_objects() {
    let cwd = temp_dir();
    git(&cwd, &["init", "-q", "--object-format=sha256"]);
    git(&cwd, &["config", "user.email", "test@example.com"]);
    git(&cwd, &["config", "user.name", "Test"]);
    fs::write(cwd.join("a.txt"), "alpha\n").unwrap();
    git(&cwd, &["add", "."]);
    git(&cwd, &["commit", "-q", "-m", "init"]);
    undone(&cwd, &[], |_| {
        fs::write(cwd.join("a.txt"), "changed\n").unwrap();
    })
    .await;
    assert_eq!(fs::read_to_string(cwd.join("a.txt")).unwrap(), "alpha\n");
}

#[tokio::test]
async fn a_subfolder_of_a_repository_keeps_the_ignore_rules_above_it() {
    let top = user_repo();
    fs::write(top.join(".gitignore"), "cache/\n/pkg/out.log\n").unwrap();
    let cwd = top.join("pkg");
    fs::create_dir_all(cwd.join("cache")).unwrap();
    for name in ["cache/x", "out.log", "src.txt"] {
        fs::write(cwd.join(name), "one").unwrap();
    }
    let (_, shell) = service(&cwd, 100).await;
    let step = shell.begin(request(&[])).await.unwrap();
    for name in ["cache/x", "out.log", "src.txt"] {
        fs::write(cwd.join(name), "two").unwrap();
    }
    assert_eq!(step.finish().await.files, 1);
}

#[tokio::test]
async fn a_setup_that_failed_is_tried_again() {
    let cwd = user_repo();
    let (_, shell) = service(&cwd, 100).await;
    drop(shell);
    fs::write(cwd.join(".flecten/shadow/index"), "broken").unwrap();
    let snapshots = snapshots(&cwd, SnapshotLimits::default());
    assert!(snapshots.warm().await.is_some());
    assert_eq!(snapshots.warm().await, None);
}

#[tokio::test]
async fn what_old_commands_left_in_the_shadow_folder_goes_at_the_next_start() {
    let cwd = user_repo();
    drop(service(&cwd, 100).await);
    let shadow = cwd.join(".flecten/shadow");
    let object = |text: &str| {
        fs::write(cwd.join("left.txt"), text).unwrap();
        let git_dir = format!("--git-dir={}", shadow.display());
        let hash = git(&cwd, &[&git_dir, "hash-object", "-w", "left.txt"]);
        let (folder, name) = hash.trim().split_at(2);
        shadow.join("objects").join(folder).join(name)
    };
    let (old, new) = (object("old"), object("new"));
    fs::remove_file(cwd.join("left.txt")).unwrap();
    let days = Duration::from_secs(2 * 24 * 60 * 60);
    // Git writes an object as read-only, and Windows dates only a file that can be written.
    let object = fs::read(&old).unwrap();
    fs::remove_file(&old).unwrap();
    fs::write(&old, object).unwrap();
    let file = fs::File::options().write(true).open(&old).unwrap();
    file.set_modified(std::time::SystemTime::now() - days)
        .unwrap();
    drop(file);
    let (_, shell) = service(&cwd, 100).await;
    let gone = async {
        while old.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), gone)
        .await
        .unwrap();
    assert!(new.exists() && shell.begin(request(&[])).await.is_ok());
}
