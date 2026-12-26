use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use fl_base::paths::{project_paths, session_paths};
use fl_base::testing::temp_dir;
use fl_config::SessionsConfig;
use fl_events::storage::SessionListOptions;
use fl_ports::SessionPool;
use fl_session_host::{Pool, SavedSessions, SessionStorage, export_session};
use fl_store::events::session_index_path;
use serde_json::{Value, json};

use crate::support::{finished, put, record, started, storage};
use crate::world::{World, run, stop};

type Forgotten = Arc<Mutex<Vec<String>>>;

fn saved(cwd: &Path, pool: &Arc<Pool>, logs: &Arc<SessionStorage>) -> (SavedSessions, Forgotten) {
    let forgotten = Forgotten::default();
    let forget = Arc::clone(&forgotten);
    let saved = SavedSessions::new(
        cwd.to_owned(),
        Arc::new(SessionsConfig::default),
        Arc::clone(pool) as _,
        Arc::clone(logs) as _,
        Arc::new(move |id| {
            forget.lock().unwrap().push(id);
            Box::pin(async {})
        }),
    );
    (saved, forgotten)
}

#[tokio::test]
async fn only_finished_old_chats_go_to_the_trash_and_old_trash_is_emptied() {
    let dir = temp_dir();
    let logs = storage(&dir);
    for id in ["s_old", "s_recent", "s_running", "s_queue", "s_busy"] {
        record(&logs, [started(id, id)]).await;
        if id != "s_running" {
            record(&logs, [finished(id)]).await;
        }
    }
    logs.close_all().await.unwrap();
    let index = session_index_path(&dir);
    let mut listed: Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    for session in listed["sessions"].as_array_mut().unwrap() {
        if session["id"] != "s_recent" {
            session["updatedAt"] = "2000-01-01T00:00:00.000Z".into();
        }
    }
    fs::write(&index, listed.to_string()).unwrap();
    let queue = json!({
        "version": 1,
        "items": [{ "id": "q", "text": "next", "createdAt": 1, "mode": "queue", "state": "pending" }],
    });
    put(
        &session_paths(&dir, "s_queue").unwrap().queue,
        queue.to_string(),
    );
    let trash = project_paths(&dir).flecten.join("trash");
    for id in ["s_expired", "s_fresh"] {
        fs::create_dir_all(trash.join(id)).unwrap();
    }
    let mut old = fs::File::options();
    old.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS as for every folder.
        old.access_mode(0x100).custom_flags(0x0200_0000);
    }
    let old = old.open(trash.join("s_expired")).unwrap();
    old.set_modified(SystemTime::UNIX_EPOCH).unwrap();

    let world = World::new(None, Vec::new());
    world.asks.store(true, SeqCst);
    let pool = world.pool();
    let busy = tokio::spawn(pool.send(run(Some("s_busy"), "go")));
    crate::support::until("the chat works", || pool.busy("s_busy")).await;
    let (saved, forgotten) = saved(&dir, &pool, &logs);
    let mut ids: Vec<_> = saved.list(SessionListOptions::default()).await.unwrap();
    ids.sort_by(|a, b| a.id.cmp(&b.id));
    let ids: Vec<_> = ids.iter().map(|session| session.id.as_str()).collect();
    assert_eq!(ids, ["s_busy", "s_queue", "s_recent", "s_running"]);
    assert_eq!(*forgotten.lock().unwrap(), ["s_old"]);
    assert!(trash.join("s_old/events.jsonl").exists());
    assert!(trash.join("s_fresh").exists() && !trash.join("s_expired").exists());

    let unsure = saved.delete("s_recent", false).await.unwrap_err();
    assert_eq!(unsure.message, "delete requires confirm: true");
    let working = saved.delete("s_busy", true).await.unwrap_err();
    assert_eq!(
        working.message,
        "Stop the active run before deleting this task."
    );
    assert_eq!(saved.delete("s_recent", true).await.unwrap().id, "s_recent");
    assert_eq!(forgotten.lock().unwrap().last().unwrap(), "s_recent");
    saved.settled().await;
    pool.send(stop(Some("s_busy"))).await.unwrap();
    busy.await.unwrap().unwrap();
}

#[tokio::test]
async fn an_exported_chat_is_a_whole_copy_of_its_own() {
    let dir = temp_dir();
    let source = session_paths(&dir, "s_export").unwrap();
    let line = "{\"schemaVersion\":1,\"event\":{\"type\":\"notice.applied\",\"text\":\"saved\"}}\n";
    put(&source.events, line);
    let path = export_session(&dir, "s_export").await.unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), line);

    let picture = source.attachments.join("saved.bin");
    put(&picture, [0, 1, 2, 3, 255]);
    let path = export_session(&dir, "s_export").await.unwrap();
    let copy = path.parent().unwrap();
    let exports = project_paths(&dir).flecten.join("exports");
    assert_eq!(copy.parent().unwrap(), exports);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            (mode(&exports), mode(copy), mode(&path)),
            (0o700, 0o700, 0o600)
        );
    }
    fs::write(&picture, "changed").unwrap();
    fs::remove_file(&source.events).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), line);
    assert_eq!(
        fs::read(copy.join("attachments/saved.bin")).unwrap(),
        [0, 1, 2, 3, 255]
    );

    fs::write(&source.events, line).unwrap();
    fs::create_dir(source.attachments.join("folder")).unwrap();
    let refused = export_session(&dir, "s_export").await.unwrap_err();
    assert_eq!(
        refused.message,
        "Session export rejects non-regular attachments."
    );
    #[cfg(unix)]
    {
        fs::remove_dir(source.attachments.join("folder")).unwrap();
        fs::remove_file(&source.events).unwrap();
        std::os::unix::fs::symlink("/etc/hostname", &source.events).unwrap();
        let refused = export_session(&dir, "s_export").await.unwrap_err();
        assert_eq!(refused.message, "Session export rejects symbolic links.");
    }
    assert!(export_session(&dir, "../escape").await.is_err());
    assert_eq!(
        fs::read_dir(&exports).unwrap().count(),
        2,
        "nothing half done stays"
    );
}
