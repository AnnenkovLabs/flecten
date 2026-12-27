//! Migrations that an older version began.

use std::fs;
use std::path::Path;

use fl_base::hash::sha256_hex;
use fl_base::testing::temp_dir;
use fl_store::storage_migration::{damaged_storage_record, repair_storage_records};
use serde_json::{Value, json};

use crate::migration::{accept, current, is_required, kept, migrate, migrate_until};
use crate::support::{put, read_json, text};

/// A plan of the first version, which hashed the caches too.
fn full_plan(root: &Path, phase: &str) -> Value {
    let (file_mode, folder_mode) = if cfg!(windows) {
        (0o666, 0o666)
    } else {
        (0o600, 0o700)
    };
    let file = |path: &str| {
        let bytes = fs::read(current(root, path)).unwrap();
        json!({ "path": path, "kind": "file", "mode": file_mode, "hash": sha256_hex(&bytes), "size": bytes.len() })
    };
    let entries = json!([file("memory.json"), { "path": "shadow", "kind": "directory", "mode": folder_mode }, file("shadow/a")]);
    json!({
        "version": 1, "root": root, "phase": phase, "alias": false,
        "sources": [{ "name": "current", "entries": entries }],
    })
}

pub fn old_store(root: &Path) {
    put(&current(root, "memory.json"), "original memory");
    put(&current(root, "shadow/a"), "old shadow bytes");
    #[cfg(unix)]
    for (path, mode) in [
        ("memory.json", 0o600),
        ("shadow", 0o700),
        ("shadow/a", 0o600),
    ] {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(current(root, path), fs::Permissions::from_mode(mode)).unwrap();
    }
}

#[tokio::test]
async fn an_old_plan_starts_again_without_the_caches() {
    for phase in ["planned", "backed-up", "merged", "verified"] {
        let dir = temp_dir();
        old_store(&dir);
        put(
            &kept(&dir, "originals/current/shadow/partial"),
            "partial backup",
        );
        let raw = full_plan(&dir, phase).to_string();
        put(&kept(&dir, "state.json"), &raw);
        if phase == "merged" {
            // An earlier run stopped right after it had put the old plan aside.
            put(&kept(&dir, "state-0-full.json"), &raw);
        }
        migrate(&[&dir]).await.unwrap();
        assert_eq!(text(&kept(&dir, "state-0-full.json")), raw);
        assert_eq!(
            text(&kept(&dir, "originals/current/shadow/partial")),
            "partial backup"
        );
        assert_eq!(
            text(&kept(&dir, "originals-1/current/memory.json")),
            "original memory"
        );
        let state = read_json(&kept(&dir, "state.json"));
        assert_eq!(
            (&state["revision"], &state["sources"][0]["scope"]),
            (&json!(1), &json!("durable"))
        );
        accept(&dir).await.unwrap();
    }
}

#[tokio::test]
async fn an_old_plan_that_already_moved_stores_keeps_its_own_rules() {
    let dir = temp_dir();
    old_store(&dir);
    let mut plan = full_plan(&dir, "retiring");
    plan["merged"] = json!([plan["sources"][0]["entries"][0]]);
    let backup = kept(&dir, "originals/current");
    fs::create_dir_all(backup.join("shadow")).unwrap();
    fs::create_dir_all(kept(&dir, "staging")).unwrap();
    for path in ["memory.json", "shadow/a"] {
        fs::copy(current(&dir, path), backup.join(path)).unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(backup.join("shadow"), fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::copy(
        current(&dir, "memory.json"),
        kept(&dir, "staging/memory.json"),
    )
    .unwrap();
    put(&kept(&dir, "state.json"), plan.to_string());
    migrate(&[&dir]).await.unwrap();
    let state = read_json(&kept(&dir, "state.json"));
    assert_eq!(
        (&state["revision"], &state["sources"][0]["scope"]),
        (&json!(0), &json!("full"))
    );
    assert_eq!(
        text(&kept(&dir, "retired-current/shadow/a")),
        "old shadow bytes"
    );
    accept(&dir).await.unwrap();
}

#[tokio::test]
async fn a_damaged_or_hostile_record_is_refused() {
    let dir = temp_dir();
    old_store(&dir);
    let mut hostile = full_plan(&dir, "retiring");
    hostile["sources"][0]["entries"][0]["path"] = "../../escape".into();
    let mut future = full_plan(&dir, "planned");
    future["version"] = 2.into();
    for record in ["{".to_owned(), hostile.to_string(), future.to_string()] {
        put(&kept(&dir, "state.json"), &record);
        let error = migrate(&[&dir]).await.unwrap_err();
        let place = fl_base::paths::resolve(&kept(&dir, "state.json"))
            .display()
            .to_string();
        assert!(error.message.contains(&place), "{}", error.message);
        assert_eq!(text(&kept(&dir, "state.json")), record);
        assert_eq!(text(&current(&dir, "memory.json")), "original memory");
    }
}

#[tokio::test]
async fn a_damaged_record_is_set_aside_only_where_no_chat_can_get_lost() {
    let find = async |root: &Path| damaged_storage_record(&[root.to_owned()]).await.unwrap();
    let repair = |root: &Path| repair_storage_records(&[root.to_owned()]);

    // The stores still stand: the copies made so far are kept and the move starts again.
    let dir = temp_dir();
    old_store(&dir);
    migrate_until(&dir, "backed-up").await;
    put(&kept(&dir, "state.json"), "{broken");
    assert!(find(&dir).await.unwrap().can_repair);
    repair(&dir).await.unwrap();
    assert_eq!(text(&kept(&dir, "damaged-1/state.json")), "{broken");
    let copy = kept(&dir, "damaged-1/originals/current/memory.json");
    assert_eq!(text(&copy), "original memory");
    migrate(&[&dir]).await.unwrap();

    // The store is published: used since then, it only gets its mark again.
    put(&kept(&dir, "state.json"), "{broken");
    put(&current(&dir, "memory.json"), "newer memory");
    repair(&dir).await.unwrap();
    assert!(!is_required(&dir).await);
    put(&kept(&dir, "accepted.json"), "");
    assert_eq!(
        find(&dir).await.unwrap().path.file_name().unwrap(),
        "accepted.json"
    );
    repair(&dir).await.unwrap();
    assert!(!is_required(&dir).await);
    assert_eq!(text(&current(&dir, "memory.json")), "newer memory");
    assert_eq!(find(&dir).await, None);

    // In the middle of the move nothing is touched.
    let dir = temp_dir();
    old_store(&dir);
    migrate_until(&dir, "retired").await;
    put(&kept(&dir, "state.json"), "{broken");
    assert!(!find(&dir).await.unwrap().can_repair);
    repair(&dir).await.unwrap_err();
    assert_eq!(text(&kept(&dir, "state.json")), "{broken");

    // The folder of the report: a broken record and nothing else.
    let dir = temp_dir();
    put(&kept(&dir, "state.json"), "{broken");
    repair(&dir).await.unwrap();
    assert!(!is_required(&dir).await);
}
