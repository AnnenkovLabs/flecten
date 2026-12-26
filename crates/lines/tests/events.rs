use std::sync::{Arc, Mutex};

use fl_base::time;
use fl_ports::testing::text_turn;
use fl_proto_services::lines::{LinesDecision, LinesDevice, LinesHeld};
use serde_json::{Value, json};

use crate::support::{Stage, gate, lock, row, say, until};

const HOUR: i64 = 3_600_000;

fn mail(key: &str) -> Value {
    json!({
        "kind": "plugin", "source": "Mail", "trust": "relay", "body": "New mail", "dedupeKey": key,
    })
}

/// The files of a person who was last here half a day ago.
fn away() -> [(&'static str, String); 1] {
    let at = time::iso(time::now_ms() - 12 * HOUR);
    [(
        "activity.jsonl",
        format!("{}\n", json!({ "at": at, "device": "phone" })),
    )]
}

#[tokio::test]
async fn the_gate_decides_whether_an_event_wakes_a_line() {
    let long = json!({ "act": false, "reason": "x".repeat(400) }).to_string();
    let stage = Stage::new(vec![
        text_turn(&format!("```json\n{long}\n```")),
        text_turn("no idea"),
        say("news", &[]),
    ])
    .await;
    let line = stage.line();
    let logged = Arc::<Mutex<Vec<String>>>::default();
    let kept = logged.clone();
    stage
        .home
        .record_to(move |event| lock(&kept).push(serde_json::to_string(event).unwrap()));
    stage.home.relay(mail("first")).await.unwrap();
    let skipped = row(&line, |_| true).unwrap();
    assert_eq!(skipped.entry.decision, LinesDecision::Skipped);
    assert_eq!(skipped.entry.reason, "x".repeat(300));
    assert_eq!(stage.model.requests()[0].max_tokens, 4096);
    // The same event does not even reach the gate.
    stage.home.relay(mail("first")).await.unwrap();
    assert_eq!(stage.model.requests().len(), 1);

    // An answer that cannot be read must not lose the event.
    stage.home.relay(mail("second")).await.unwrap();
    let woken = row(&line, |_| true).unwrap();
    assert_eq!(woken.entry.gate_reason.as_deref(), Some("gate failed"));
    assert!(woken.says[0].id == "news");
    assert!(stage.seen().contains("New mail"));
    // The log says why, and the screen does not.
    let logged = lock(&logged).clone();
    assert!(
        logged.len() == 1 && logged[0].contains("gate_failed"),
        "{logged:?}"
    );
    stage.end().await;
}

#[tokio::test]
async fn a_message_held_while_the_person_is_away_arrives_when_they_return() {
    let stage = Stage::with(vec![gate(true), say("news", &[])], &away()).await;
    let line = stage.line();
    stage
        .home
        .update("lines", json!({ "initiative": true }))
        .await
        .unwrap();
    assert_eq!(stage.home.state().unwrap()["presence"]["state"], "away");
    stage.home.relay(mail("one")).await.unwrap();
    let held = stage.result("news").unwrap();
    assert_eq!(held.output, "Held: away");
    assert_eq!(held.data.unwrap()["delivered"], false);
    assert_eq!(
        row(&line, |_| true).unwrap().entry.decision,
        LinesDecision::Held
    );
    assert!(lock(&stage.pushed).is_empty());

    stage
        .home
        .activity(LinesDevice::Phone, false)
        .await
        .unwrap();
    let data = stage.result("news").unwrap().data.unwrap();
    assert_eq!(data["delivered"], true);
    assert_eq!(
        row(&line, |_| true).unwrap().entry.decision,
        LinesDecision::Spoke
    );
    assert!(lock(&line.book).digest.is_empty());
    assert_eq!(*lock(&stage.pushed), ["Lines: news"]);
    stage.end().await;
}

#[tokio::test]
async fn a_line_without_initiative_keeps_its_words_for_the_digest() {
    let stage = Stage::new(vec![gate(true), say("news", &[])]).await;
    stage
        .home
        .update("lines", json!({ "initiative": false }))
        .await
        .unwrap();
    stage.home.relay(mail("one")).await.unwrap();
    let data = stage.result("news").unwrap().data.unwrap();
    assert_eq!(data["held"], LinesHeld::InitiativeOff.as_str());
    assert_eq!(lock(&stage.line().book).digest.len(), 1);
    stage.end().await;
}

#[tokio::test]
async fn a_thread_that_is_due_wakes_its_line_once() {
    let stage = Stage::new(vec![say("hello", &[]), say("due", &["ship"])]).await;
    let line = stage.line();
    let due = time::iso(time::now_ms() - 25 * HOUR);
    let thread = json!({
        "id": "ship", "title": "Reminder", "description": "Send a reminder", "status": "todo",
        "waitingOn": "lines", "due": due,
        "source": { "kind": "task", "ref": "reminder", "quote": "Remind me" },
    });
    let saving = lock(&line.book).upsert(thread, true, true).unwrap().1;
    saving.await.unwrap();
    // The nightly run is not what this is about.
    let today = time::local_date(time::now_ms());
    lock(&line.book)
        .channels
        .schedule
        .insert("reconcile".to_owned(), today);
    stage.home.start();
    until("the greeting", || stage.result("hello").is_some()).await;
    for _ in 0..2 {
        stage.minute().await;
        until("the reminder", || stage.result("due").is_some()).await;
    }
    until("the turn", || lock(&line.book).current.is_none()).await;
    assert!(stage.seen().contains("Reason: thread due"));
    assert!(stage.seen().contains("This run was due at"));
    assert!(
        lock(&line.book)
            .thread("ship")
            .unwrap()
            .waiting_on
            .is_none()
    );
    assert_eq!(stage.model.requests().len(), 2);
    stage.end().await;
}

#[tokio::test]
async fn a_paused_line_only_notes_what_happened() {
    let stage = Stage::new(vec![text_turn("Hi")]).await;
    let line = stage.line();
    let watch = json!({
        "title": "Builds", "instruction": "Look", "news": "Failures", "when": { "every": { "minutes": 60 } },
    });
    let id = line.save_watch(watch).await.unwrap();
    stage.home.pause(Some("lines"), true).await.unwrap();
    assert!(!line.watch(&id).unwrap().watch.enabled);
    stage.home.relay(mail("one")).await.unwrap();
    assert_eq!(row(&line, |_| true).unwrap().entry.reason, "paused");
    // The person still gets an answer.
    stage.say(&line, "hi").await;
    assert_eq!(stage.model.requests().len(), 1);
    stage.home.pause(Some("lines"), false).await.unwrap();
    assert!(line.watch(&id).unwrap().watch.enabled);

    let messages = stage.home.pause(None, true).await.unwrap();
    assert_eq!(messages, ["No active tasks."]);
    assert!(line.paused() && !lock(&line.book).channels.paused);
    assert_eq!(stage.home.state().unwrap()["paused"], true);
    stage.home.pause(None, false).await.unwrap();
    assert!(line.watch(&id).unwrap().watch.enabled);
    stage.end().await;
}

#[tokio::test]
async fn an_incident_wakes_the_line_that_works_in_the_project() {
    let stage = Stage::new(vec![say("first", &[]), gate(false)]).await;
    let project = stage.project.clone();
    let made = json!({ "name": "Release", "projects": [project] });
    let made = stage.home.create(made).await.unwrap();
    until("the greeting", || stage.result("first").is_some()).await;
    stage
        .home
        .update("lines", json!({ "projects": ["/elsewhere"] }))
        .await
        .unwrap();
    let incident = json!({
        "kind": "incident", "source": "Health", "trust": "relay", "body": "Crash loop",
        "dedupeKey": "i1", "project": project,
    });
    stage.home.relay(incident).await.unwrap();
    let release = stage.home.find(&made.id).unwrap();
    assert_eq!(row(&release, |_| true).unwrap().entry.source, "Health");
    assert!(row(&stage.line(), |_| true).is_none());
    let last = stage.home.remove("lines").await;
    assert!(last.is_ok());
    assert_eq!(lock(&stage.pool.closed).len(), 1);
    let kept = stage.home.remove(&made.id).await.unwrap_err();
    assert_eq!(kept.message, "Keep at least one line.");
    stage.end().await;
}

#[tokio::test]
async fn a_digest_that_failed_is_told_the_next_time() {
    let stage = Stage::with(vec![gate(true), say("news", &[])], &away()).await;
    let line = stage.line();
    stage
        .home
        .update("lines", json!({ "initiative": false }))
        .await
        .unwrap();
    stage.home.relay(mail("one")).await.unwrap();
    assert_eq!(lock(&line.book).digest.len(), 1);
    // The model has no more turns, so the digest of the return fails.
    stage
        .home
        .activity(LinesDevice::Desktop, false)
        .await
        .unwrap();
    until("the digest", || {
        row(&line, |row| row.entry.decision == LinesDecision::Failed).is_some()
    })
    .await;
    until("the item", || lock(&line.book).digest.len() == 1).await;
    stage.end().await;
}
