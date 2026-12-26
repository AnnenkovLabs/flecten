use std::fs;

use fl_base::testing::temp_dir;
use fl_store::storage_migration::{accept_storage_migration, interrupted_storage_migration};
use serde_json::json;

use crate::migration::{
    accept, assert_ready, current, is_required, journal, kept, legacy, message, migrate,
    migrate_until,
};
use crate::migration_old_plan::old_store;
use crate::support::{put, text};

#[tokio::test]
async fn a_stop_after_every_phase_goes_on_with_both_histories() {
    for phase in [
        "planned",
        "backed-up",
        "merged",
        "verified",
        "retiring",
        "retired",
        "published",
        "ready",
    ] {
        let dir = temp_dir();
        put(
            &current(&dir, "sessions/first/events.jsonl"),
            journal("first", "hi"),
        );
        put(
            &legacy(&dir, "sessions/second/events.jsonl"),
            journal("second", "hi"),
        );
        migrate_until(&dir, phase).await;
        assert!(is_required(&dir).await);
        assert!(
            interrupted_storage_migration(&[dir.to_owned()])
                .await
                .unwrap()
        );
        migrate(&[&dir]).await.unwrap();
        for (store, id) in [("current", "first"), ("legacy", "second")] {
            let path = format!("originals/{store}/sessions/{id}/events.jsonl");
            assert_eq!(text(&kept(&dir, &path)), journal(id, "hi"));
        }
        assert_ready(&dir, &["first", "second"]).await;
    }
}

#[tokio::test]
async fn a_stop_between_a_rename_and_its_record_goes_on() {
    let dir = temp_dir();
    put(
        &current(&dir, "sessions/chat/events.jsonl"),
        journal("chat", "hi"),
    );
    migrate_until(&dir, "retiring").await;
    fs::rename(current(&dir, ""), kept(&dir, "retired-current")).unwrap();
    migrate_until(&dir, "retired").await;
    fs::rename(kept(&dir, "staging"), current(&dir, "")).unwrap();
    migrate(&[&dir]).await.unwrap();
    assert_ready(&dir, &["chat"]).await;
}

#[tokio::test]
async fn a_folder_lost_with_the_power_is_made_again_from_the_backup() {
    // A half made staging folder is as good as none.
    for (phase, lost) in [
        ("retiring", ".flecten"),
        ("retired", "staging"),
        ("retired", "staging/checkpoints"),
    ] {
        let dir = temp_dir();
        put(&current(&dir, "memory.json"), "original");
        put(&current(&dir, "checkpoints/a"), "checkpoint");
        migrate_until(&dir, phase).await;
        let lost = if lost == ".flecten" {
            dir.join(lost)
        } else {
            kept(&dir, lost)
        };
        fs::remove_dir_all(lost).unwrap();
        migrate(&[&dir]).await.unwrap();
        accept(&dir).await.unwrap();
        for store in [current(&dir, ""), kept(&dir, "originals/current")] {
            assert_eq!(text(&store.join("memory.json")), "original");
            assert_eq!(text(&store.join("checkpoints/a")), "checkpoint");
        }
    }
}

#[tokio::test]
async fn data_that_changed_on_the_way_is_never_replaced() {
    let dir = temp_dir();
    put(&current(&dir, "memory.json"), "original");
    put(&current(&dir, "shadow/a"), "shadow");
    migrate_until(&dir, "retiring").await;
    fs::rename(current(&dir, ""), kept(&dir, "retired-current")).unwrap();
    put(&kept(&dir, "retired-current/memory.json"), "changed");
    assert!(
        message(migrate(&[&dir]))
            .await
            .contains("Preserve its rebuildable originals")
    );
    assert_eq!(text(&kept(&dir, "retired-current/memory.json")), "changed");
    assert_eq!(text(&kept(&dir, "retired-current/shadow/a")), "shadow");

    let dir = temp_dir();
    put(&current(&dir, "memory.json"), "original");
    migrate_until(&dir, "retiring").await;
    put(&current(&dir, "memory.json"), "changed");
    assert!(
        message(migrate(&[&dir]))
            .await
            .starts_with("Storage changed since backup at")
    );
    put(&kept(&dir, "originals/current/memory.json"), "changed");
    assert!(
        message(migrate(&[&dir]))
            .await
            .starts_with("Backup hash verification failed at")
    );
    assert_eq!(text(&current(&dir, "memory.json")), "changed");
    assert!(message(accept(&dir)).await.contains("must finish"));
}

#[tokio::test]
async fn a_damaged_copy_is_never_published() {
    for (phase, damaged, refused) in [
        ("merged", "staging", "Staging hash verification failed at"),
        (
            "backed-up",
            "originals/current",
            "Backup hash verification failed at",
        ),
    ] {
        let dir = temp_dir();
        put(&current(&dir, "memory.json"), "original");
        migrate_until(&dir, phase).await;
        put(&kept(&dir, damaged).join("memory.json"), "damaged");
        let error = message(migrate(&[&dir])).await;
        assert!(error.starts_with(refused), "{error}");
        assert_eq!(text(&current(&dir, "memory.json")), "original");
        assert!(!kept(&dir, "accepted.json").exists());
    }
}

#[tokio::test]
async fn one_damaged_root_keeps_all_of_them_unaccepted() {
    let (first, second) = (temp_dir(), temp_dir());
    let roots = [first.to_owned(), second.to_owned()];
    for root in [&first, &second] {
        put(&current(root, "memory.json"), "original");
    }
    migrate(&[&first, &second]).await.unwrap();
    put(&current(&second, "memory.json"), "damaged");
    let error = message(accept_storage_migration(&roots)).await;
    assert!(
        error.starts_with("Published storage failed hash verification"),
        "{error}"
    );
    for root in [&first, &second] {
        assert!(!kept(root, "accepted.json").exists());
        assert!(!kept(root, "engine.lock").exists());
    }
    put(&current(&second, "memory.json"), "original");
    accept_storage_migration(&roots).await.unwrap();
    assert!(!is_required(&first).await && !is_required(&second).await);
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_cannot_be_written_keeps_its_data() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    put(
        &current(&dir, "sessions/chat/events.jsonl"),
        journal("chat", "hi"),
    );
    migrate_until(&dir, "planned").await;
    let mode = |mode| fs::set_permissions(&*dir, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let failed = migrate(&[&dir]).await;
    mode(0o700);
    failed.unwrap_err();
    assert_eq!(
        text(&current(&dir, "sessions/chat/events.jsonl")),
        journal("chat", "hi")
    );
    migrate(&[&dir]).await.unwrap();
    assert_ready(&dir, &["chat"]).await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_running_core_stops_the_migration_and_an_old_lock_does_not() {
    let dir = temp_dir();
    put(
        &legacy(&dir, "sessions/chat/events.jsonl"),
        journal("chat", "hi"),
    );
    let holder = |pid: u32| json!({ "pid": pid, "token": "t", "startedAt": crate::support::TS });
    let lock = legacy(&dir, "sidecar.lock");
    put(
        &lock,
        holder(std::os::unix::process::parent_id()).to_string(),
    );
    assert!(
        message(migrate(&[&dir]))
            .await
            .starts_with("A core is still using")
    );
    assert!(!kept(&dir, "state.json").exists());
    // The pid of this process was somebody else's before.
    put(&lock, holder(std::process::id()).to_string());
    migrate(&[&dir]).await.unwrap();
    assert_ready(&dir, &["chat"]).await;
}

#[tokio::test]
async fn an_accepted_store_belongs_to_the_running_program() {
    let dir = temp_dir();
    is_required(&dir).await;
    put(&current(&dir, "memory.json"), "runtime update");
    put(
        &current(&dir, "sidecar.lock"),
        json!({ "pid": std::process::id() }).to_string(),
    );
    put(&kept(&dir, "state.json"), "obsolete broken transaction");
    #[cfg(unix)]
    let mode = |mode| {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(kept(&dir, ""), fs::Permissions::from_mode(mode)).unwrap();
    };
    #[cfg(unix)]
    mode(0o500);
    assert!(!is_required(&dir).await);
    migrate(&[&dir]).await.unwrap();
    accept(&dir).await.unwrap();
    #[cfg(unix)]
    mode(0o700);
    assert_eq!(text(&current(&dir, "memory.json")), "runtime update");
}

#[tokio::test]
async fn acceptance_goes_on_with_the_roots_that_are_left() {
    let (first, second) = (temp_dir(), temp_dir());
    let roots = [first.to_owned(), second.to_owned()];
    put(&current(&first, "memory.json"), "first");
    put(&legacy(&second, "memory.json"), "second");
    migrate(&[&first, &second]).await.unwrap();
    accept(&first).await.unwrap();
    put(&current(&first, "memory.json"), "runtime update");
    assert!(interrupted_storage_migration(&roots).await.unwrap());
    migrate(&[&first, &second]).await.unwrap();
    accept_storage_migration(&roots).await.unwrap();
    assert!(!is_required(&second).await);
    assert_eq!(text(&current(&first, "memory.json")), "runtime update");
}

#[tokio::test]
async fn windows_that_start_together_take_turns_after_a_dead_one() {
    let dir = temp_dir();
    put(
        &legacy(&dir, "sessions/chat/events.jsonl"),
        journal("chat", "hi"),
    );
    // A lock with this pid that nobody here holds is left from before a restart.
    put(
        &kept(&dir, "engine.lock"),
        json!({ "pid": std::process::id(), "token": "dead" }).to_string(),
    );
    let runs = tokio::join!(migrate(&[&dir]), migrate(&[&dir]), migrate(&[&dir]));
    runs.0.and(runs.1).and(runs.2).unwrap();
    let locks = fs::read_dir(kept(&dir, "")).unwrap().flatten();
    let locks = locks.filter(|entry| entry.file_name().to_string_lossy().contains(".lock"));
    assert_eq!(locks.count(), 0);
    assert_ready(&dir, &["chat"]).await;
}

#[tokio::test]
async fn a_lock_whose_pid_belongs_to_another_program_is_taken_over() {
    let dir = temp_dir();
    old_store(&dir);
    let mut other = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    for start in [json!(null), json!("1")] {
        let lock = json!({ "pid": other.id(), "token": "left-behind", "start": start });
        put(&kept(&dir, "engine.lock"), lock.to_string());
        fl_store::storage_migration::inspect_storage_migration(&[dir.to_path_buf()])
            .await
            .unwrap();
        assert!(!kept(&dir, "engine.lock").exists());
    }
    other.kill().unwrap();
    other.wait().unwrap();
}

#[tokio::test]
async fn a_former_name_that_is_gone_is_linked_again() {
    let dir = temp_dir();
    old_store(&dir);
    migrate(&[&dir]).await.unwrap();
    accept(&dir).await.unwrap();
    // On Windows the link is one of a folder.
    let link = dir.join(".liquid");
    std::fs::remove_file(&link)
        .or_else(|_| std::fs::remove_dir(&link))
        .unwrap();
    let roots = [dir.to_path_buf()];
    assert!(
        !fl_store::storage_migration::inspect_storage_migration(&roots)
            .await
            .unwrap()
    );
    assert!(dir.join(".liquid").is_symlink());
}
