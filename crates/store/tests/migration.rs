use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_base::Result;
use fl_base::testing::temp_dir;
use fl_events::storage::SessionListOptions;
use fl_store::events::list_sessions;
use fl_store::storage_migration::{
    MigrationStep, accept_storage_migration, inspect_storage_migration,
    interrupted_storage_migration, migrate_storage_roots,
};
use serde_json::json;

use crate::support::{answer, lines, put, read_json, started, text};

/// A path below the root: the current store, the former one or a file of the migration.
pub fn current(root: &Path, path: &str) -> PathBuf {
    root.join(".flecten").join(path)
}

pub fn legacy(root: &Path, path: &str) -> PathBuf {
    root.join(".liquid").join(path)
}

pub fn kept(root: &Path, path: &str) -> PathBuf {
    root.join(".flecten-migration/v1").join(path)
}

pub fn migrate(roots: &[&Path]) -> impl Future<Output = Result<()>> + use<> {
    let roots: Vec<PathBuf> = roots.iter().map(|root| root.to_path_buf()).collect();
    migrate_storage_roots(&roots, Box::new(|_, _, _| {}))
}

/// Migrates until the record on the disk says `phase`, and stops there as a killed process does.
pub async fn migrate_until(root: &Path, phase: &'static str) {
    let state = kept(root, "state.json");
    let stop = move |_: MigrationStep, _: &Path, _: &[PathBuf]| {
        assert_ne!(
            read_json(&state)["phase"],
            phase,
            "the test stops the migration here"
        );
    };
    migrate_storage_roots(&[root.to_owned()], Box::new(stop))
        .await
        .unwrap_err();
}

pub async fn accept(root: &Path) -> Result<()> {
    accept_storage_migration(&[root.to_owned()]).await
}

pub async fn is_required(root: &Path) -> bool {
    inspect_storage_migration(&[root.to_owned()]).await.unwrap()
}

pub async fn message(work: impl Future<Output = Result<()>>) -> String {
    work.await.unwrap_err().message
}

pub fn journal(id: &str, prompt: &str) -> String {
    lines(&[started(id, prompt), answer(id, "Original answer")])
}

/// Every file with its content and every folder.
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut entries = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for child in fs::read_dir(folder).unwrap() {
            let path = child.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_owned();
            if path.is_dir() {
                entries.insert(name, None);
                folders.push(path);
            } else {
                entries.insert(name, Some(fs::read(path).unwrap()));
            }
        }
    }
    entries
}

pub async fn assert_ready(root: &Path, ids: &[&str]) {
    assert_eq!(
        legacy(root, "").canonicalize().unwrap(),
        current(root, "").canonicalize().unwrap()
    );
    assert!(!kept(root, "accepted.json").exists() && is_required(root).await);
    accept(root).await.unwrap();
    let sessions = list_sessions(root, SessionListOptions::default())
        .await
        .unwrap();
    let mut listed: Vec<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
    listed.sort_unstable();
    assert_eq!(listed, ids);
    assert!(!is_required(root).await);
}

#[tokio::test]
async fn a_folder_without_data_gets_its_store_at_once() {
    let dir = temp_dir();
    let new = dir.join("new");
    assert!(
        !inspect_storage_migration(&[dir.to_owned(), dir.to_owned(), new.clone()])
            .await
            .unwrap()
    );
    for root in [&*dir, &new] {
        assert!(legacy(root, "").is_dir() && kept(root, "accepted.json").exists());
        assert!(
            !interrupted_storage_migration(&[root.to_owned()])
                .await
                .unwrap()
        );
    }
    inspect_storage_migration(&[PathBuf::new()])
        .await
        .unwrap_err();
}

#[tokio::test]
async fn a_store_is_copied_verified_and_accepted_apart() {
    for start in ["legacy", "current", "aliased"] {
        let dir = temp_dir();
        let store = if start == "legacy" {
            legacy(&dir, "")
        } else {
            current(&dir, "")
        };
        put(
            &store.join("sessions/chat/events.jsonl"),
            journal("chat", "hi"),
        );
        put(&store.join("checkpoints/objects/example"), [0, 1, 255]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |mode| fs::Permissions::from_mode(mode);
            fs::set_permissions(store.join("checkpoints/objects/example"), mode(0o640)).unwrap();
            if start == "aliased" {
                std::os::unix::fs::symlink(".flecten", dir.join(".liquid")).unwrap();
            }
        }
        let original = tree(&store);
        assert!(is_required(&dir).await);
        assert!(message(accept(&dir)).await.contains("must finish"));
        let steps: Arc<Mutex<Vec<(MigrationStep, usize)>>> = Arc::default();
        let heard = steps.clone();
        let progress = move |step, _: &Path, backups: &[PathBuf]| {
            heard.lock().unwrap().push((step, backups.len()))
        };
        migrate_storage_roots(&[dir.to_owned()], Box::new(progress))
            .await
            .unwrap();
        let steps = steps.lock().unwrap().clone();
        for step in [
            MigrationStep::Inspect,
            MigrationStep::Backup,
            MigrationStep::Merge,
            MigrationStep::Verify,
            MigrationStep::Publish,
        ] {
            assert!(steps.contains(&(step, 1)), "{step:?}");
        }
        let name = if start == "legacy" {
            "originals/legacy"
        } else {
            "originals/current"
        };
        assert_eq!(tree(&kept(&dir, name)), original);
        assert_eq!(tree(&current(&dir, "")), original);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let copied = fs::metadata(current(&dir, "checkpoints/objects/example")).unwrap();
            assert_eq!(copied.permissions().mode() & 0o777, 0o640);
        }
        assert!(
            interrupted_storage_migration(&[dir.to_owned()])
                .await
                .unwrap()
        );
        assert_ready(&dir, &["chat"]).await;
    }
}

#[tokio::test]
async fn two_stores_become_one_and_what_can_be_made_again_is_put_aside() {
    let (dir, outside) = (temp_dir(), temp_dir());
    let summary = |id: &str| {
        json!({
            "id": id, "title": id, "project": "p", "createdAt": crate::support::TS, "updatedAt": crate::support::TS,
            "messageCount": 1, "lastPrompt": "hi",
        })
    };
    for (store, id) in [(current(&dir, ""), "first"), (legacy(&dir, ""), "second")] {
        put(
            &store.join(format!("sessions/{id}/events.jsonl")),
            journal(id, "hi"),
        );
        put(&store.join(format!("checkpoints/objects/{id}")), id);
        for derived in [
            "cache/models.json",
            "diagnostics/events.jsonl",
            "shadow/index",
        ] {
            put(&store.join(derived), id);
        }
        put(&store.join("shared.bin"), [0, 255]);
        let index = json!({ "version": 2, "sessions": [summary(id), summary("both")] });
        put(&store.join("sessions/index.json"), index.to_string());
    }
    put(&outside.join("never-copied"), "outside data");
    // A walk through the caches would stop at a socket.
    #[cfg(unix)]
    let _socket = std::os::unix::net::UnixListener::bind(current(&dir, "cache/s")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&*outside, current(&dir, "external-link")).unwrap();
    migrate(&[&dir]).await.unwrap();
    assert!(!current(&dir, "shadow").exists() && !kept(&dir, "originals/current/shadow").exists());
    assert_eq!(
        text(&kept(&dir, "retired-legacy/cache/models.json")),
        "second"
    );
    assert_eq!(text(&current(&dir, "checkpoints/objects/second")), "second");
    #[cfg(unix)]
    assert_eq!(
        fs::read_link(current(&dir, "external-link")).unwrap(),
        *outside
    );
    let index = read_json(&current(&dir, "sessions/index.json"));
    let ids: Vec<&str> = index["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["first", "both", "second"]);
    accept(&dir).await.unwrap();
}

#[tokio::test]
async fn the_longer_of_two_journals_wins_only_when_it_continues_the_other() {
    let dir = temp_dir();
    let whole = journal("same", "hi");
    let first = format!("{}\n", whole.lines().next().unwrap());
    put(&current(&dir, "sessions/same/events.jsonl"), &first);
    put(&legacy(&dir, "sessions/same/events.jsonl"), &whole);
    migrate(&[&dir]).await.unwrap();
    assert_eq!(text(&current(&dir, "sessions/same/events.jsonl")), whole);
    assert_eq!(
        text(&kept(&dir, "originals/current/sessions/same/events.jsonl")),
        first
    );
    assert_ready(&dir, &["same"]).await;
}

#[tokio::test]
async fn a_conflict_changes_nothing_and_can_be_corrected() {
    let differing = [
        ("memory.json", "first".to_owned(), "second".to_owned()),
        (
            "sessions/same/events.jsonl",
            journal("same", "first"),
            journal("same", "second"),
        ),
        // Half a line more is damage, not a longer chat.
        (
            "sessions/cut/events.jsonl",
            journal("cut", "hi"),
            journal("cut", "hi") + "{\"seq\":3",
        ),
    ];
    for (path, left, right) in differing {
        let dir = temp_dir();
        put(&current(&dir, path), &left);
        put(&legacy(&dir, path), &right);
        let error = message(migrate(&[&dir])).await;
        assert!(error.starts_with(&format!("Storage conflict at {path}.")));
        let originals = fl_base::paths::resolve(&kept(&dir, "originals"));
        assert!(error.contains(originals.to_str().unwrap()));
        assert!(error.ends_with("Keep saved copies unchanged."));
        assert!(
            message(migrate(&[&dir]))
                .await
                .starts_with("Storage conflict")
        );
        for store in [
            &current(&dir, path),
            &kept(&dir, &format!("originals/current/{path}")),
        ] {
            assert_eq!(text(store), left);
        }
        for store in [
            &legacy(&dir, path),
            &kept(&dir, &format!("originals/legacy/{path}")),
        ] {
            assert_eq!(text(store), right);
        }

        put(&legacy(&dir, path), &left);
        migrate(&[&dir]).await.unwrap();
        assert_eq!(
            text(&kept(&dir, &format!("originals/legacy/{path}"))),
            right
        );
        assert_eq!(
            text(&kept(&dir, &format!("originals-1/legacy/{path}"))),
            left
        );
        accept(&dir).await.unwrap();
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_foreign_link_is_never_followed() {
    let (dir, outside) = (temp_dir(), temp_dir());
    put(&current(&dir, "memory.json"), "canonical");
    put(&outside.join("memory.json"), "outside");
    std::os::unix::fs::symlink(&*outside, dir.join(".liquid")).unwrap();
    assert!(is_required(&dir).await);
    assert!(
        message(migrate(&[&dir]))
            .await
            .starts_with("Unsafe legacy alias")
    );
    assert_eq!(text(&outside.join("memory.json")), "outside");
}
