use std::fs;
use std::path::PathBuf;

use fl_base::hash::sha256_hex;
use fl_base::testing::{TempDir, temp_dir};
use fl_store::storage_migration::{inspect_storage_migration, interrupted_storage_migration};
use serde_json::json;

use crate::migration::{accept, current, is_required, kept, legacy, message, migrate};
use crate::support::{put, read_json, text};

/// A folder for the project before and after its move.
fn places() -> (TempDir, PathBuf, PathBuf) {
    let dir = temp_dir();
    let (original, moved) = (dir.join("original"), dir.join("moved"));
    fs::create_dir(&original).unwrap();
    (dir, original, moved)
}

#[tokio::test]
async fn a_moved_store_is_verified_and_accepted_again() {
    for is_migrated in [false, true] {
        let (_dir, original, moved) = places();
        if is_migrated {
            put(&legacy(&original, "memory.json"), "original memory");
            migrate(&[&original]).await.unwrap();
            accept(&original).await.unwrap();
        } else {
            assert!(!is_required(&original).await);
        }
        put(&current(&original, "memory.json"), "latest memory");
        let acceptance = text(&kept(&original, "accepted.json"));
        fs::rename(&original, &moved).unwrap();
        let interrupted = || interrupted_storage_migration(std::slice::from_ref(&moved));
        assert!(is_required(&moved).await && !interrupted().await.unwrap());
        assert!(
            message(accept(&moved))
                .await
                .starts_with("Verify relocated storage")
        );
        migrate(&[&moved]).await.unwrap();
        assert_eq!(text(&kept(&moved, "accepted.json")), acceptance);
        assert!(interrupted().await.unwrap());
        // A restart goes on with the same proof.
        migrate(&[&moved]).await.unwrap();
        accept(&moved).await.unwrap();
        assert!(!is_required(&moved).await);
        assert_eq!(
            read_json(&kept(&moved, "accepted.json"))["root"],
            json!(moved)
        );
        assert_eq!(text(&legacy(&moved, "memory.json")), "latest memory");
        if is_migrated {
            assert_eq!(
                text(&kept(&moved, "originals/legacy/memory.json")),
                "original memory"
            );
        }
    }
}

#[tokio::test]
async fn a_change_after_the_check_is_never_accepted() {
    let (_dir, original, moved) = places();
    is_required(&original).await;
    put(&current(&original, "memory.json"), "before");
    fs::rename(&original, &moved).unwrap();
    migrate(&[&moved]).await.unwrap();
    put(&current(&moved, "memory.json"), "after");
    assert!(
        message(accept(&moved))
            .await
            .contains("changed after verification")
    );
    assert!(
        message(migrate(&[&moved]))
            .await
            .contains("changed after verification")
    );
    assert_eq!(
        read_json(&kept(&moved, "accepted.json"))["root"],
        json!(original)
    );
    assert_eq!(text(&current(&moved, "memory.json")), "after");
}

#[cfg(unix)]
#[tokio::test]
async fn only_the_exact_former_link_is_replaced() {
    use std::os::unix::fs::symlink;
    // The second round stopped right after the former link was put aside.
    for is_stopped in [false, true] {
        let (_dir, original, moved) = places();
        is_required(&original).await;
        fs::remove_file(original.join(".liquid")).unwrap();
        symlink(original.join(".flecten"), original.join(".liquid")).unwrap();
        put(&current(&original, "memory.json"), "moved memory");
        fs::rename(&original, &moved).unwrap();
        // Another project may be at the old place by now.
        put(&current(&original, "memory.json"), "other project");
        let key = sha256_hex(json!([original, moved]).to_string().as_bytes());
        let archived = kept(&moved, &format!("relocation-{key}-legacy"));
        if is_stopped {
            fs::rename(moved.join(".liquid"), &archived).unwrap();
        }
        migrate(&[&moved]).await.unwrap();
        accept(&moved).await.unwrap();
        assert_eq!(fs::read_link(archived).unwrap(), original.join(".flecten"));
        assert_eq!(text(&legacy(&moved, "memory.json")), "moved memory");
        assert_eq!(text(&current(&original, "memory.json")), "other project");
    }

    let (_dir, original, moved) = places();
    is_required(&original).await;
    fs::rename(&original, &moved).unwrap();
    fs::remove_file(moved.join(".liquid")).unwrap();
    put(&original.join("memory.json"), "unrelated data");
    symlink(&original, moved.join(".liquid")).unwrap();
    assert!(
        message(migrate(&[&moved]))
            .await
            .starts_with("Unsafe legacy alias")
    );
    assert_eq!(fs::read_link(moved.join(".liquid")).unwrap(), original);
}

#[tokio::test]
async fn an_unaccepted_migration_stays_with_its_folder() {
    let (_dir, original, moved) = places();
    put(&legacy(&original, "memory.json"), "original");
    migrate(&[&original]).await.unwrap();
    fs::rename(&original, &moved).unwrap();
    let inspected = inspect_storage_migration(std::slice::from_ref(&moved))
        .await
        .unwrap_err();
    assert!(
        inspected
            .message
            .starts_with("Migration belongs to a different root")
    );
    assert!(message(migrate(&[&moved])).await.contains("different root"));
    assert_eq!(
        text(&kept(&moved, "originals/legacy/memory.json")),
        "original"
    );
}
