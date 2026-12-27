use std::fs;
use std::path::Path;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_checkpoints::{CheckpointStore, PruneOptions};
use fl_ports::codes::checkpoint as codes;
use fl_ports::{
    CheckpointCapture, CheckpointChange, CheckpointTarget, Checkpoints, FileImage, FileImages,
    RestoreOptions, RestoreSkipReason,
};

fn capture_of(paths: &[&str]) -> CheckpointCapture {
    CheckpointCapture {
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        label: "edit".to_owned(),
        tool: "write".to_owned(),
        session_id: Some("s_1".to_owned()),
        ..CheckpointCapture::default()
    }
}

async fn restore(store: &CheckpointStore, id: &str, target: CheckpointTarget) -> Vec<String> {
    let result = store
        .restore(id, target, RestoreOptions::default(), Abort::new())
        .await
        .unwrap();
    [result.restored, result.removed].concat()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[tokio::test]
async fn undo_and_redo_of_edits_creations_and_deletions() {
    let dir = temp_dir();
    fs::write(dir.join("a.txt"), "v1").unwrap();
    fs::write(dir.join("b.txt"), "beta").unwrap();
    let store = CheckpointStore::new(&dir, None);
    let taken = store
        .capture(
            capture_of(&["a.txt", "./b.txt", "new.txt", "a.txt"]),
            Abort::new(),
        )
        .await
        .unwrap();
    assert_eq!(taken.files.len(), 3);
    assert_eq!(taken.bytes, 6);

    fs::write(dir.join("a.txt"), "v2").unwrap();
    fs::remove_file(dir.join("b.txt")).unwrap();
    fs::write(dir.join("new.txt"), "made").unwrap();
    let diff = store.diff(&taken.id, Abort::new()).await.unwrap();
    let statuses: Vec<_> = diff.files.iter().map(|file| file.status).collect();
    use CheckpointChange::{Added, Deleted, Modified};
    assert_eq!(statuses, [Modified, Deleted, Added]);

    let done = store
        .record_after(&taken.id, None, None, Abort::new())
        .await
        .unwrap();
    assert!(done.finalized_at.is_some());
    restore(&store, &taken.id, CheckpointTarget::Before).await;
    assert_eq!(read(&dir.join("a.txt")), "v1");
    assert_eq!(read(&dir.join("b.txt")), "beta");
    assert!(!dir.join("new.txt").exists());

    restore(&store, &taken.id, CheckpointTarget::After).await;
    assert_eq!(read(&dir.join("a.txt")), "v2");
    assert!(!dir.join("b.txt").exists());
    assert_eq!(read(&dir.join("new.txt")), "made");
}

#[tokio::test]
async fn later_edits_secrets_and_other_tasks_are_protected() {
    let dir = temp_dir();
    fs::write(dir.join("a.txt"), "v1").unwrap();
    fs::write(dir.join(".env"), "old").unwrap();
    let store = CheckpointStore::new(&dir, None);
    let mut capture = capture_of(&["a.txt", ".env"]);
    let image = |text: &str| {
        Some(FileImage {
            content: text.into(),
            mode: Some(0o644),
        })
    };
    capture.after = Some(FileImages::from([
        ("a.txt".to_owned(), image("v2")),
        (".env".to_owned(), image("new")),
    ]));
    let taken = store.capture(capture, Abort::new()).await.unwrap();
    fs::write(dir.join("a.txt"), "later").unwrap();
    fs::write(dir.join(".env"), "new").unwrap();

    let result = store
        .restore(
            &taken.id,
            CheckpointTarget::Before,
            RestoreOptions::default(),
            Abort::new(),
        )
        .await
        .unwrap();
    let reasons: Vec<_> = result.skipped.iter().map(|skip| skip.reason).collect();
    assert_eq!(
        reasons,
        [RestoreSkipReason::Conflict, RestoreSkipReason::Protected]
    );

    let other = RestoreOptions {
        expected_session_id: Some("s_2".to_owned()),
        force: true,
        ..RestoreOptions::default()
    };
    let error = store
        .restore(&taken.id, CheckpointTarget::Before, other, Abort::new())
        .await
        .unwrap_err();
    assert_eq!(error.code, codes::INVALID_OPTIONS);
    assert_eq!(read(&dir.join("a.txt")), "later");
}

#[tokio::test]
async fn bad_paths_links_and_missing_data_are_typed_errors() {
    let dir = temp_dir();
    fs::write(dir.join("a.txt"), "v1").unwrap();
    let store = CheckpointStore::new(&dir, None);
    let code = async |paths: &[&str]| {
        store
            .capture(capture_of(paths), Abort::new())
            .await
            .unwrap_err()
            .code
    };
    assert_eq!(code(&["../out"]).await, codes::INVALID_PATH);
    assert_eq!(code(&["/etc/passwd"]).await, codes::INVALID_PATH);
    assert_eq!(code(&[]).await, codes::INVALID_OPTIONS);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("a.txt"), dir.join("link")).unwrap();
        std::os::unix::fs::symlink(&*dir, dir.join("up")).unwrap();
        assert_eq!(code(&["link"]).await, codes::SYMLINK);
        assert_eq!(code(&["up/a.txt"]).await, codes::SYMLINK);
    }
    assert_eq!(store.get("../x").await.unwrap_err().code, codes::INVALID_ID);
    assert_eq!(
        store.get("cp_none").await.unwrap_err().code,
        codes::MANIFEST_MISSING
    );

    let stopped = Abort::new();
    stopped.cancel();
    assert!(
        store
            .capture(capture_of(&["a.txt"]), stopped)
            .await
            .is_err()
    );
    assert!(store.list().await.unwrap().is_empty());

    let taken = store
        .capture(capture_of(&["a.txt"]), Abort::new())
        .await
        .unwrap();
    fs::write(dir.join("a.txt"), "v2").unwrap();
    store
        .record_after(&taken.id, None, None, Abort::new())
        .await
        .unwrap();
    let hash = taken.files[0].before_hash.clone().unwrap();
    fs::remove_file(store.root().join("objects").join(hash)).unwrap();
    let error = store
        .restore(
            &taken.id,
            CheckpointTarget::Before,
            RestoreOptions::default(),
            Abort::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, codes::OBJECT_MISSING);
    assert_eq!(read(&dir.join("a.txt")), "v2");
}

#[tokio::test]
async fn prune_keeps_referenced_objects_and_skips_broken_manifests() {
    let dir = temp_dir();
    let store = CheckpointStore::new(&dir, None);
    fs::write(dir.join("a.txt"), "v1").unwrap();
    let old = store
        .capture(capture_of(&["a.txt"]), Abort::new())
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    fs::write(dir.join("a.txt"), "v22").unwrap();
    let new = store
        .capture(capture_of(&["a.txt"]), Abort::new())
        .await
        .unwrap();
    fs::write(store.root().join("manifests/cp_broken.json"), "{broken").unwrap();

    let listed: Vec<_> = store
        .list()
        .await
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(listed, [new.id.clone(), old.id.clone()]);
    let options = PruneOptions {
        keep: Some(1),
        max_age_ms: None,
        ..PruneOptions::default()
    };
    let pruned = store.prune(options, Abort::new()).await.unwrap();
    assert_eq!(pruned.removed, [old.id]);
    assert_eq!((pruned.objects_removed, pruned.bytes_freed), (1, 2));
    assert_eq!(
        restore(&store, &new.id, CheckpointTarget::Before).await,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn the_oldest_checkpoints_go_when_their_contents_take_too_much() {
    let dir = temp_dir();
    let store = CheckpointStore::new(&dir, None);
    let mut made = Vec::new();
    for text in ["aaaa", "bbbb", "cccc"] {
        fs::write(dir.join("a.txt"), text).unwrap();
        let captured = store.capture(capture_of(&["a.txt"]), Abort::new()).await;
        made.push(captured.unwrap().id);
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    for (max, left) in [(8, 2), (1, 1)] {
        let options = PruneOptions {
            max_bytes: Some(max),
            ..PruneOptions::default()
        };
        store.prune(options, Abort::new()).await.unwrap();
        let kept: Vec<_> = store.list().await.unwrap();
        let kept: Vec<_> = kept.into_iter().rev().map(|c| c.id).collect();
        assert_eq!(kept, made[3 - left..]);
    }
}

#[tokio::test]
async fn contents_that_were_already_read_are_what_undo_brings_back() {
    let dir = temp_dir();
    fs::write(dir.join("pre.txt"), "disk").unwrap();
    let store = CheckpointStore::new(&dir, None);
    let image = FileImage {
        content: "memory".into(),
        mode: None,
    };
    let mut capture = capture_of(&["pre.txt", "later.txt"]);
    capture.before = FileImages::from([
        ("./pre.txt".to_owned(), Some(image)),
        ("later.txt".to_owned(), None),
    ]);
    fs::write(dir.join("later.txt"), "later").unwrap();
    let taken = store.capture(capture, Abort::new()).await.unwrap();
    assert_eq!(taken.bytes, 6);
    store
        .record_after(&taken.id, None, None, Abort::new())
        .await
        .unwrap();
    restore(&store, &taken.id, CheckpointTarget::Before).await;
    assert_eq!(read(&dir.join("pre.txt")), "memory");
    assert!(!dir.join("later.txt").exists());
}

#[tokio::test]
async fn an_unfinished_checkpoint_cannot_be_done_again_or_undone_for_its_task() {
    let dir = temp_dir();
    let file = dir.join("a.txt");
    fs::write(&file, "one").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o640)).unwrap();
    let store = CheckpointStore::new(&dir, None);
    let taken = store
        .capture(capture_of(&["a.txt"]), Abort::new())
        .await
        .unwrap();
    fs::remove_file(&file).unwrap();
    fs::write(&file, "two").unwrap();
    let own = || RestoreOptions {
        expected_session_id: Some("s_1".to_owned()),
        ..RestoreOptions::default()
    };
    for (target, options) in [
        (CheckpointTarget::After, RestoreOptions::default()),
        (CheckpointTarget::Before, own()),
    ] {
        let error = store
            .restore(&taken.id, target, options, Abort::new())
            .await
            .unwrap_err();
        assert!(
            error.message.contains("no after state"),
            "{}",
            error.message
        );
        assert_eq!(read(&file), "two");
    }
    store
        .record_after(&taken.id, None, None, Abort::new())
        .await
        .unwrap();
    for (target, text) in [
        (CheckpointTarget::Before, "one"),
        (CheckpointTarget::After, "two"),
    ] {
        store
            .restore(&taken.id, target, own(), Abort::new())
            .await
            .unwrap();
        assert_eq!(read(&file), text);
        #[cfg(unix)]
        if text == "one" {
            let mode = std::os::unix::fs::PermissionsExt::mode(
                &fs::metadata(&file).unwrap().permissions(),
            );
            assert_eq!(mode & 0o777, 0o640);
        }
    }
}

#[tokio::test]
async fn equal_contents_are_kept_once_until_the_last_checkpoint_is_too_old() {
    let dir = temp_dir();
    let store = CheckpointStore::new(&dir, None);
    let mut ids = Vec::new();
    for text in ["a", "b", "a"] {
        fs::write(dir.join("f.txt"), text).unwrap();
        ids.push(
            store
                .capture(capture_of(&["f.txt"]), Abort::new())
                .await
                .unwrap()
                .id,
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let objects = || fs::read_dir(store.root().join("objects")).unwrap().count();
    assert_eq!(objects(), 2);
    let last = PruneOptions {
        keep: Some(1),
        max_age_ms: None,
        ..PruneOptions::default()
    };
    let pruned = store.prune(last, Abort::new()).await.unwrap();
    assert_eq!(
        (
            pruned.removed.len(),
            pruned.objects_removed,
            pruned.bytes_freed
        ),
        (2, 1, 1)
    );
    assert_eq!(
        (store.list().await.unwrap()[0].id.as_str(), objects()),
        (ids[2].as_str(), 1)
    );
    let old = PruneOptions {
        keep: None,
        max_age_ms: Some(0),
        ..PruneOptions::default()
    };
    assert_eq!(
        store.prune(old, Abort::new()).await.unwrap().removed,
        ids[2..]
    );
    assert_eq!(objects(), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn a_rollback_goes_on_past_what_is_in_the_way_and_leaves_no_folders_of_the_step() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    let mode = |name: &str| fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o777;
    for name in ["a", "moved", "run.sh"] {
        fs::write(dir.join(name), name).unwrap();
    }
    fs::set_permissions(dir.join("run.sh"), fs::Permissions::from_mode(0o644)).unwrap();
    fs::create_dir(dir.join("kept")).unwrap();
    // A folder made before the step is older than its checkpoint.
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let store = CheckpointStore::new(&dir, None);
    let paths = ["a", "a/b", "moved", "run.sh", "kept/new", "made/deep/file"];
    let mut capture = capture_of(&paths);
    let image = |name: &str| {
        Some(FileImage {
            content: name.into(),
            mode: Some(0o644),
        })
    };
    capture.before = paths
        .iter()
        .map(|path| {
            let before = ["a", "moved", "run.sh"].contains(path);
            ((*path).to_owned(), before.then(|| image(path)).flatten())
        })
        .collect();
    let taken = store.capture(capture, Abort::new()).await.unwrap();
    // The step: `a` became a folder, `moved` a link, `run.sh` executable.
    fs::remove_file(dir.join("a")).unwrap();
    fs::create_dir(dir.join("a")).unwrap();
    fs::write(dir.join("a/b"), "b").unwrap();
    fs::remove_file(dir.join("moved")).unwrap();
    std::os::unix::fs::symlink("run.sh", dir.join("moved")).unwrap();
    fs::set_permissions(dir.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(dir.join("kept/new"), "n").unwrap();
    fs::create_dir_all(dir.join("made/deep")).unwrap();
    fs::write(dir.join("made/deep/file"), "f").unwrap();

    // Unfinished: what differs from before may be somebody's later work.
    let result = store
        .restore(
            &taken.id,
            CheckpointTarget::Before,
            RestoreOptions::default(),
            Abort::new(),
        )
        .await
        .unwrap();
    assert!(
        result.restored.is_empty() && result.removed.is_empty(),
        "{result:?}"
    );
    assert_eq!(read(&dir.join("kept/new")), "n");

    let forced = RestoreOptions {
        force: true,
        ..RestoreOptions::default()
    };
    let result = store
        .restore(&taken.id, CheckpointTarget::Before, forced, Abort::new())
        .await
        .unwrap();
    assert_eq!(read(&dir.join("a")), "a");
    assert!(dir.join("kept").is_dir() && !dir.join("made").exists());
    let skipped: Vec<_> = result
        .skipped
        .iter()
        .map(|skip| skip.path.as_str())
        .collect();
    assert_eq!(skipped, ["moved"]);

    // A step that changed nothing but the permissions.
    fs::set_permissions(dir.join("run.sh"), fs::Permissions::from_mode(0o644)).unwrap();
    let taken = store
        .capture(capture_of(&["run.sh"]), Abort::new())
        .await
        .unwrap();
    fs::set_permissions(dir.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    store
        .record_after(&taken.id, None, None, Abort::new())
        .await
        .unwrap();
    restore(&store, &taken.id, CheckpointTarget::Before).await;
    assert_eq!(mode("run.sh"), 0o644);
}
