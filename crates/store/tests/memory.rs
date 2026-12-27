use std::fs;
use std::path::Path;
use std::sync::Arc;

use fl_base::hash::sha256_hex;
use fl_base::testing::temp_dir;
use fl_events::memory::{MemoryForget, MemoryReconciliation, MemoryStatus, MemoryWrite};
use fl_ports::MemoryPort;
use fl_store::memory::MemoryStore;
use serde_json::{Value, json};

use crate::support::{TS, put, read_json, text};

const SECRET: &str = "opaque-provider-key";

fn store(cwd: &Path, limit: usize) -> MemoryStore {
    let secrets = Arc::new(|| vec![SECRET.to_owned()]);
    MemoryStore::with_file(cwd, Path::new(".flecten/memory.json"), limit, secrets).unwrap()
}

fn draft(key: &str, content: &str) -> Value {
    json!({
        "key": key, "kind": "decision", "summary": "Short", "content": content, "reason": "Said so",
        "cues": ["style"], "priority": "normal",
        "sources": [{ "sessionId": "s", "role": "user", "quote": content, "digest": sha256_hex(b"x"), "reference": "m_1" }],
    })
}

fn write(key: &str, content: &str, revision: Option<u64>) -> MemoryWrite {
    let write: MemoryWrite = serde_json::from_value(draft(key, content)).unwrap();
    MemoryWrite {
        expected_revision: revision,
        ..write
    }
}

fn record(number: usize, status: &str) -> Value {
    let mut record = draft(&format!("key/{number}"), "kept");
    let more = json!({ "id": format!("mem_{number}"), "revision": 1, "status": status, "createdAt": TS, "updatedAt": TS });
    record
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    record
}

async fn error(
    change: impl Future<Output = fl_base::Result<fl_events::memory::MemoryRecord>>,
) -> String {
    change.await.unwrap_err().message
}

#[tokio::test]
async fn a_record_keeps_its_versions_and_the_same_call_changes_nothing() {
    let dir = temp_dir();
    let memory = store(&dir, 500);
    let first = memory.put(write("answers", "short", None)).await.unwrap();
    assert_eq!((first.revision, first.status), (1, MemoryStatus::Active));
    let bytes = text(memory.path());
    assert!(
        bytes.starts_with(r#"{"version":2,"records":[{"key":"answers""#) && bytes.ends_with("}\n")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(memory.path()).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(
        memory.put(write("answers", "short", None)).await.unwrap(),
        first
    );
    assert_eq!(text(memory.path()), bytes);

    let stale = "Memory revision conflict; read the current record before changing it";
    assert_eq!(
        error(memory.put(write("answers", "long", None))).await,
        stale
    );
    let second = memory.put(write("answers", "long", Some(1))).await.unwrap();
    assert_eq!(
        (second.revision, &second.id, &second.created_at),
        (2, &first.id, &first.created_at)
    );
    let stale = "Memory revision conflict; read the current record before forgetting it";
    assert_eq!(error(memory.forget(&first.id, 1)).await, stale);
    let gone = memory.forget(&first.id, 2).await.unwrap();
    assert_eq!((gone.revision, gone.status), (3, MemoryStatus::Forgotten));
    assert_eq!(memory.forget(&first.id, 2).await.unwrap(), gone);
    assert_eq!(
        error(memory.forget("none", 1)).await,
        "Memory record not found"
    );
    assert_eq!(
        read_json(memory.path())["history"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(store(&dir, 500).list().await.unwrap(), [gone]);
}

#[cfg(unix)]
#[tokio::test]
async fn two_stores_of_one_file_never_lose_a_change() {
    let dir = temp_dir();
    fs::create_dir_all(dir.join("real")).unwrap();
    std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
    let stores = ["real", "link"].map(|folder| {
        MemoryStore::with_file(
            &dir,
            &dir.join(folder).join("memory.json"),
            500,
            Arc::new(Vec::new),
        )
        .unwrap()
    });
    assert_eq!(stores[0].path(), stores[1].path());
    let keys: Vec<String> = (0..20).map(|number| format!("k{number}")).collect();
    let changes = keys
        .iter()
        .zip(stores.iter().cycle())
        .map(|(key, store)| store.put(write(key, "x", None)));
    for saved in futures_util::future::join_all(changes).await {
        saved.unwrap();
    }
    assert_eq!(stores[1].list().await.unwrap().len(), 20);
    let race = tokio::join!(
        stores[0].put(write("k0", "left", Some(1))),
        stores[1].put(write("k0", "right", Some(1))),
    );
    assert_eq!(usize::from(race.0.is_ok()) + usize::from(race.1.is_ok()), 1);
}

#[tokio::test]
async fn several_changes_are_made_together_or_not_at_all() {
    let dir = temp_dir();
    let memory = store(&dir, 2);
    let first = memory.put(write("a", "one", None)).await.unwrap();
    memory.put(write("b", "two", None)).await.unwrap();
    let full = "Memory capacity reached; forget an obsolete record before adding another";
    assert_eq!(error(memory.put(write("c", "three", None))).await, full);
    let forget = |revision| {
        vec![MemoryForget {
            id: first.id.clone(),
            expected_revision: revision,
        }]
    };
    let bytes = text(memory.path());
    let invalid = "Invalid memory reconciliation: check all operations and evidence";
    let nine = (0..9)
        .map(|number| write(&format!("n{number}"), "x", None))
        .collect();
    for (save, forget, message) in [
        (vec![], vec![], invalid),
        (nine, vec![], invalid),
        (vec![write("Not A Key", "x", None)], forget(1), invalid),
        (
            vec![write("c", "x", None), write("c", "y", None)],
            vec![],
            "Memory reconciliation repeats a key",
        ),
        (
            vec![write("a", "x", Some(1))],
            forget(1),
            "Memory reconciliation repeats a target",
        ),
        (
            vec![write("c", "x", None)],
            forget(9),
            "Memory revision conflict; read the current record before forgetting it",
        ),
        (
            vec![write("b", "x", Some(9))],
            forget(1),
            "Memory revision conflict; read the current record before changing it",
        ),
    ] {
        let error = memory
            .reconcile(MemoryReconciliation { save, forget })
            .await
            .unwrap_err();
        assert_eq!(error.message, message);
    }
    assert_eq!(text(memory.path()), bytes);
    let change = MemoryReconciliation {
        save: vec![write("c", "three", None)],
        forget: forget(1),
    };
    let done = memory.reconcile(change).await.unwrap();
    assert_eq!((done.saved.len(), done.forgotten.len()), (1, 1));
    assert_eq!(memory.list().await.unwrap().len(), 3);
}

#[tokio::test]
async fn secrets_and_unfounded_records_never_reach_the_disk() {
    let dir = temp_dir();
    let memory = store(&dir, 500);
    let saved = memory
        .put(write("a", &format!("key {SECRET}"), None))
        .await
        .unwrap();
    assert!(!saved.content.contains(SECRET) && !text(memory.path()).contains(SECRET));
    let invalid = "Invalid memory write: check fields and source evidence";
    let change = |field: &str, value: Value| {
        let mut draft = draft("b", "x");
        draft[field] = value;
        serde_json::from_value::<MemoryWrite>(draft).unwrap()
    };
    let source = |role: &str| json!([{ "sessionId": "s", "role": role, "quote": "q", "digest": sha256_hex(b"x"), "reference": "r" }]);
    let mut wrong = source("user");
    wrong[0]["digest"] = "beef".into();
    let mut lesson = change("kind", "lesson".into());
    lesson.sources = serde_json::from_value(source("tool")).unwrap();
    for write in [
        lesson,
        change("sources", json!([])),
        change("sources", wrong),
        change("sources", source("legacy")),
        change("content", "  ".into()),
        change("content", "x".repeat(8001).into()),
        change("expiresAt", "tomorrow".into()),
    ] {
        assert_eq!(error(memory.put(write)).await, invalid);
    }
}

#[tokio::test]
async fn a_damaged_file_is_never_replaced() {
    let dir = temp_dir();
    let memory = store(&dir, 500);
    memory.put(write("a", "one", None)).await.unwrap();
    let corrupt = "Memory file is corrupt; the original file was preserved";
    let invalid = "Memory file is invalid; the original file was preserved";
    let twice = json!({ "version": 2, "records": [record(1, "active"), record(1, "active")], "history": [] }).to_string();
    for (damaged, message) in [
        ("{", corrupt),
        (r#"{"version":3}"#, invalid),
        (&twice, invalid),
    ] {
        put(memory.path(), damaged);
        assert_eq!(memory.list().await.unwrap_err().message, message);
        assert_eq!(error(memory.put(write("b", "x", None))).await, message);
        assert_eq!(text(memory.path()), damaged);
    }
    fs::remove_file(memory.path()).unwrap();
    assert!(memory.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn records_of_the_first_version_stay_but_nothing_vouches_for_them() {
    let dir = temp_dir();
    let memory = store(&dir, 500);
    let long = format!("{}end", " ".repeat(300));
    let old = |id: &str, text: &str| {
        json!({
            "id": id, "text": text, "kind": "taste", "source": { "sessionId": "old" }, "weight": 0.5,
            "createdAt": TS, "updatedAt": TS, "tags": ["t"],
        })
    };
    put(
        memory.path(),
        json!({ "version": 1, "records": [old("m1", "Likes tea"), old("m2", &long)] }).to_string(),
    );
    let records = memory.list().await.unwrap();
    let first = serde_json::to_value(&records[0]).unwrap();
    assert_eq!(first["key"], format!("legacy/{}", sha256_hex(b"m1")));
    assert_eq!(
        (&first["kind"], &first["cues"]),
        (&json!("context"), &json!(["legacy-unverified", "t"]))
    );
    assert_eq!(
        (
            &first["sources"][0]["role"],
            &first["sources"][0]["reference"]
        ),
        (&json!("legacy"), &json!("m1"))
    );
    assert_eq!(
        (records[1].summary.as_str(), &records[1].content),
        ("end", &long)
    );
    assert_eq!(read_json(memory.path())["version"], 2);
}

#[tokio::test]
async fn a_long_history_never_stops_new_records() {
    let dir = temp_dir();
    let memory = store(&dir, 500);
    let records: Vec<Value> = (0..5000)
        .map(|number| record(number, if number < 3 { "active" } else { "forgotten" }))
        .collect();
    let history: Vec<Value> = (0..5000).map(|number| record(number, "active")).collect();
    put(
        memory.path(),
        json!({ "version": 2, "records": records, "history": history }).to_string(),
    );
    memory
        .put(write("key/0", "changed", Some(1)))
        .await
        .unwrap();
    memory.put(write("new", "x", None)).await.unwrap();
    let file = read_json(memory.path());
    let count = |list: &str| file[list].as_array().unwrap().len();
    assert_eq!((count("records"), count("history")), (5000, 5000));
    let active = memory
        .list()
        .await
        .unwrap()
        .into_iter()
        .filter(|record| record.status == MemoryStatus::Active);
    let mut keys: Vec<String> = active.map(|record| record.key).collect();
    keys.sort();
    assert_eq!(keys, ["key/0", "key/1", "key/2", "new"]);
    assert_eq!(file["history"][0]["key"], "key/2");
}

#[tokio::test]
async fn a_defined_word_is_kept_under_its_own_key_only() {
    let dir = temp_dir();
    let word = |key: &str, kind: &str| -> MemoryWrite {
        let mut value = draft(key, "A translucent material.");
        value["kind"] = kind.into();
        value["dictionary"] = json!({ "id": "glass", "term": "Glass", "aliases": [], "category": "design",
            "definition": "A translucent material.", "sources": [] });
        serde_json::from_value(value).unwrap()
    };
    let store = store(&dir, 10);
    assert!(store.put(word("wrong/key", "vocabulary")).await.is_err());
    assert!(
        store
            .put(word("dictionary/glass", "decision"))
            .await
            .is_err()
    );
    store
        .put(word("dictionary/glass", "vocabulary"))
        .await
        .unwrap();
    let kept = self::store(&dir, 10).list().await.unwrap();
    assert_eq!(
        kept[0].dictionary.as_ref().unwrap().definition,
        "A translucent material."
    );
}

#[tokio::test]
async fn the_key_of_a_gone_record_is_free_and_a_past_expiry_is_refused() {
    let dir = temp_dir();
    let memory = store(&dir, 500);
    let first = memory.put(write("answers", "short", None)).await.unwrap();
    memory.forget(&first.id, 1).await.unwrap();
    let again = memory
        .put(write("answers", "short", Some(0)))
        .await
        .unwrap();
    assert_eq!((again.id, again.status), (first.id, MemoryStatus::Active));

    let late = MemoryWrite {
        expires_at: Some("2001-01-01T00:00:00Z".to_owned()),
        ..write("late", "x", None)
    };
    let message = error(memory.put(late)).await;
    assert!(message.contains("already past"), "{message}");
}
