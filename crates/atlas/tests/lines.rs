use std::fs;
use std::sync::{Arc, Mutex};

use fl_atlas::Atlas;
use fl_atlas::lines::{
    Activity, Book, Files, Journal, Ledger, LedgerKey, Memory, Presence, rhythm_of,
};
use fl_base::{Abort, testing, time};
use fl_proto_services::lines::{
    LinesDecision, LinesDevice, LinesJournalKind, LinesLine, LinesThreadStatus,
};
use serde_json::{Value, json};

fn row(id: &str, text: &str) -> (String, String) {
    (id.to_owned(), json!({"id": id, "text": text}).to_string())
}

#[tokio::test]
async fn a_log_is_appended_to_and_a_cut_off_line_is_dropped() {
    let dir = testing::temp_dir();
    let path = dir.join("journal.jsonl");
    let line = |id: &str, text: &str| format!("{}\n", row(id, text).1);
    fs::write(&path, line("a", "one") + &line("b", "two")).unwrap();
    let same = |value: Value| Ok(value);
    let files = Files::new(dir.to_path_buf());
    assert_eq!(files.keyed("journal.jsonl", &same).unwrap().len(), 2);
    let rows = vec![row("a", "edited"), row("b", "two"), row("c", "three")];
    files.update("journal.jsonl", rows.clone()).await.unwrap();
    files.update("journal.jsonl", rows).await.unwrap();
    let appended =
        line("a", "one") + &line("b", "two") + &line("a", "edited") + &line("c", "three");
    assert_eq!(fs::read_to_string(&path).unwrap(), appended);

    fs::write(&path, appended + "{\"id\":\"d\",\"te").unwrap();
    let restarted = Files::new(dir.to_path_buf());
    let loaded = restarted.keyed("journal.jsonl", &same).unwrap();
    assert_eq!(
        loaded.iter().map(|row| &row["text"]).collect::<Vec<_>>(),
        ["edited", "two", "three"]
    );
    let rows = vec![
        row("a", "edited"),
        row("b", "two"),
        row("c", "three"),
        row("d", "four"),
    ];
    restarted.update("journal.jsonl", rows).await.unwrap();
    let whole = line("a", "edited") + &line("b", "two") + &line("c", "three") + &line("d", "four");
    assert_eq!(fs::read_to_string(&path).unwrap(), whole);
}

fn line() -> LinesLine {
    LinesLine::parse(json!({"id": "lines", "name": "Lines", "createdAt": time::now_iso()})).unwrap()
}

fn thread(id: &str, blocked_by: &[&str]) -> Value {
    json!({"id": id, "title": id, "description": "", "status": "todo", "waitingOn": null,
        "source": {"kind": "task", "ref": "r", "quote": "q"}, "blockedBy": blocked_by})
}

#[tokio::test]
async fn threads_survive_a_restart_and_an_archived_blocker() {
    let dir = testing::temp_dir();
    let ledger = || Ledger::new(&dir, line(), Arc::new(|| {})).unwrap();
    let mut book = ledger();
    book.upsert(thread("b", &[]), false, true)
        .unwrap()
        .1
        .await
        .unwrap();
    book.upsert(thread("a", &["b"]), true, true)
        .unwrap()
        .1
        .await
        .unwrap();
    assert!(
        book.upsert(json!({"id": "b", "blockedBy": ["a"]}), false, true)
            .is_err()
    );
    assert!(
        book.upsert(json!({"id": "a", "blockedBy": ["none"]}), false, true)
            .is_err()
    );
    assert!(book.upsert(json!({"id": "new"}), false, true).is_err());
    assert_eq!(book.channels.requested, ["a"]);

    book.close("b", LinesThreadStatus::Done, "finished")
        .unwrap()
        .await
        .unwrap();
    book.threads[0].updated_at = "2020-01-01T00:00:00.000Z".into();
    book.archive().unwrap().await.unwrap();
    let (changed, saving) = book
        .upsert(json!({"id": "a", "title": "A"}), false, true)
        .unwrap();
    saving.await.unwrap();
    assert_eq!(changed.blocked_by, ["b"]);

    let added = book
        .entry(Journal::new(
            LinesJournalKind::Watch,
            "w",
            "r".repeat(400),
            LinesDecision::Silent,
        ))
        .unwrap();
    assert_eq!(added.reason.len(), 300);
    book.save(&[LedgerKey::Journal]).await.unwrap();
    let again = ledger();
    assert_eq!(again.journal, book.journal);
    assert_eq!(again.threads, book.threads);
    assert_eq!(again.state(false).unwrap().journal.len(), 1);
}

#[tokio::test]
async fn the_prompt_freezes_and_a_removed_page_does_not_break_it() {
    let dir = testing::temp_dir();
    let atlas = Atlas::with_profile(&dir, None, dir.join("profile")).unwrap();
    let space = atlas.space(None).unwrap();
    let ledger = Ledger::new(&dir, line(), Arc::new(|| {})).unwrap();
    let book: Book = Arc::new(Mutex::new(ledger));
    let memory = Memory::new(book, space.clone(), Arc::new(|| vec![line()]));
    memory.create().await.unwrap();
    let first = memory.prompt(&dir).await.unwrap();
    assert!(first.contains("## What lands") && first.contains("# Environment"));
    assert!(!first.contains("{{"));
    space
        .trash("lines/lines/persona.md", &Abort::new())
        .await
        .unwrap();
    assert_eq!(memory.prompt(&dir).await.unwrap(), first);
    memory.compact();
    assert!(
        memory
            .prompt(&dir)
            .await
            .unwrap()
            .contains("## Persona\n\n\n\n")
    );
    memory
        .changed("lines/lines/profile.md", false)
        .await
        .unwrap();
    let (notes, saving) = memory.notices();
    saving.await.unwrap();
    assert_eq!(notes.len(), 1);
}

#[tokio::test]
async fn presence_learns_rest_from_two_weeks_of_work() {
    let now = time::now_ms();
    let hour = 3_600_000;
    let rows: Vec<_> = (0..14 * 24)
        .filter(|h| h % 24 < 14)
        .rev()
        .map(|h| Activity {
            at: time::iso(now - h * hour),
            device: LinesDevice::Desktop,
        })
        .collect();
    let rhythm = rhythm_of(&rows, now);
    assert!(rhythm.days_observed >= 13 && rhythm.regular);
    assert!(
        rhythm
            .days
            .iter()
            .all(|day| day.rest_from.is_some() && day.rest_to.is_some())
    );

    let dir = testing::temp_dir();
    let mut presence = Presence::new(Files::new(dir.to_path_buf())).unwrap();
    assert_eq!(presence.describe(), "No activity recorded yet.");
    let (told, saving) = presence.record(LinesDevice::Phone, true);
    saving.await.unwrap();
    assert!(!told.returned);
    assert_eq!(presence.describe(), "Active on the phone.");
    let stored = fs::read_to_string(dir.join("checkins.json")).unwrap();
    assert_eq!(stored, "{\"awaySince\":null,\"lastWriter\":\"phone\"}\n");
}
