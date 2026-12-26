use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use fl_base::paths::session_paths;
use fl_base::testing::temp_dir;
use fl_store::events::{
    DurableEventLog, ReplayEvent, read_events, read_session, read_tolerant, replay_messages,
};
use serde_json::{Value, json};

use crate::support::{TS, answer, envelope, event, finished, put, read_json, started, text, turn};

fn add(path: &Path, text: &str) {
    let mut file = OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

async fn seqs(path: &Path) -> Vec<u64> {
    let read = read_tolerant(path).await.unwrap();
    read.envelopes.iter().map(|envelope| envelope.seq).collect()
}

#[tokio::test]
async fn appends_keep_the_order_of_the_calls() {
    let dir = temp_dir();
    let path = dir.join("s/events.jsonl");
    let log = DurableEventLog::open(&path, "s").await.unwrap();
    let appends: Vec<_> = (1..=25)
        .map(|number| log.append(event(turn("s", "started", number)), number % 5 == 0))
        .collect();
    // Even an append that nobody waits for is written.
    drop(appends);
    log.flush().await.unwrap();
    let read = read_tolerant(&path).await.unwrap();
    assert!(read.corrupt.is_empty());
    for (envelope, number) in read.envelopes.iter().zip(1..) {
        assert_eq!((envelope.seq, envelope.schema_version), (number, 1));
        assert_eq!(
            serde_json::to_value(&envelope.event).unwrap(),
            turn("s", "started", number)
        );
    }
    assert_eq!(read.envelopes.len(), 25);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    log.close().await.unwrap();
}

#[tokio::test]
async fn one_writer_per_journal_and_none_after_close() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    let log = DurableEventLog::open(&path, "s").await.unwrap();
    let error = DurableEventLog::open(&path, "s").await.err().unwrap();
    assert_eq!(error.message, "event log for session s is already open");
    let other = log
        .append(event(started("other", "hi")), false)
        .await
        .unwrap_err();
    assert!(other.message.contains("does not match"));
    log.append(event(started("s", "hi")), false).await.unwrap();
    log.close().await.unwrap();
    log.close().await.unwrap();
    log.flush().await.unwrap();
    let late = log
        .append(event(answer("s", "late")), false)
        .await
        .unwrap_err();
    assert_eq!(late.message, "event log is closed");

    let again = DurableEventLog::open(&path, "s").await.unwrap();
    again
        .append(event(answer("s", "next")), true)
        .await
        .unwrap();
    again.close().await.unwrap();
    assert_eq!(seqs(&path).await, [1, 2]);
}

#[tokio::test]
async fn an_interrupted_tail_never_takes_the_next_event_with_it() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    put(
        &path,
        format!(
            "{}\n{{\"seq\":2,\"event\":",
            envelope(1, &started("s", "hi"))
        ),
    );
    let log = DurableEventLog::open(&path, "s").await.unwrap();
    log.append(event(answer("s", "one")), false).await.unwrap();
    let error = json!({ "type": "error", "sessionId": "s", "code": "test", "message": "next" });
    log.append(event(error), false).await.unwrap();
    log.close().await.unwrap();
    assert_eq!(seqs(&path).await, [1, 2, 3]);
    assert_eq!(read_tolerant(&path).await.unwrap().corrupt[0].line, 2);

    // A whole event without its last newline survives too.
    let whole = text(&path);
    fs::write(&path, whole.trim_end()).unwrap();
    let log = DurableEventLog::open(&path, "s").await.unwrap();
    log.append(event(finished("s", "end")), false)
        .await
        .unwrap();
    log.close().await.unwrap();
    assert_eq!(seqs(&path).await, [1, 2, 3, 4]);
}

#[tokio::test]
async fn numbers_continue_after_events_this_version_cannot_read() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    let newer = json!({ "seq": 9, "ts": TS, "schemaVersion": 1, "sessionId": "s", "event": { "type": "turn.started", "sessionId": "s", "turn": "nine" } });
    put(
        &path,
        format!("{}\n{newer}\n", envelope(1, &started("s", "hi"))),
    );
    let log = DurableEventLog::open(&path, "s").await.unwrap();
    log.append(event(answer("s", "one")), false).await.unwrap();
    log.close().await.unwrap();
    assert_eq!(seqs(&path).await, [1, 10]);
}

#[tokio::test]
async fn damaged_lines_are_reported_and_hide_nothing() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    put(
        &path,
        format!(
            "{}\n{}\n",
            envelope(1, &started("s", "hi")),
            envelope(2, &answer("s", "a"))
        ),
    );
    let mut late = envelope(3, &turn("s", "started", 1));
    late["ts"] = "yesterday".into();
    let kept = envelope(5, &answer("s", "b"));
    let future = envelope(
        6,
        &json!({ "type": "future.event", "sessionId": "s", "more": 1 }),
    );
    let unread = envelope(
        7,
        &json!({ "type": "turn.started", "sessionId": "s", "turn": "x" }),
    );
    add(
        &path,
        &format!("this is not json\n\n{late}\n[1]\n{kept}\n{future}\n{unread}\n"),
    );

    let read = read_tolerant(&path).await.unwrap();
    let numbers: Vec<u64> = read.envelopes.iter().map(|envelope| envelope.seq).collect();
    assert_eq!(numbers, [1, 2, 5, 6]);
    assert_eq!(read.envelopes[3].event.name(), "future.event");
    let corrupt: Vec<_> = read
        .corrupt
        .iter()
        .map(|line| (line.line, line.payload_only))
        .collect();
    assert_eq!(corrupt, [(3, false), (5, false), (6, false), (9, true)]);
    assert!(read.corrupt.iter().all(|line| !line.error.is_empty()));
    assert!(
        read_tolerant(&dir.join("none"))
            .await
            .unwrap()
            .envelopes
            .is_empty()
    );

    let answers = read_events(path, &["message.finished"]).await.unwrap();
    assert_eq!(
        answers.iter().map(|one| one.seq).collect::<Vec<_>>(),
        [2, 5]
    );
}

#[tokio::test]
async fn credentials_are_masked_on_the_way_in_and_out() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    let secret = "sk-secretsecretsecret1234567890";
    put(&path, format!("{}\n", envelope(1, &started("s", secret))));
    let log = DurableEventLog::open(&path, "s").await.unwrap();
    log.append(event(answer("s", &format!("key {secret}"))), false)
        .await
        .unwrap();
    log.close().await.unwrap();
    assert!(!text(&path).lines().nth(1).unwrap().contains(secret));
    let read = read_tolerant(&path).await.unwrap();
    assert!(!format!("{:?}", read.envelopes).contains(secret));
}

#[tokio::test]
async fn a_chat_opens_with_the_times_of_its_journal() {
    let dir = temp_dir();
    let events = [started("s", "hi"), answer("s", "hello")];
    let path = session_paths(&dir, "s").unwrap().events;
    let shown = |events: Vec<fl_ports::TimedEvent>| -> Vec<(Value, Option<i64>)> {
        let show = |timed: fl_ports::TimedEvent| {
            (serde_json::to_value(timed.event).unwrap(), timed.timestamp)
        };
        events.into_iter().map(show).collect()
    };
    crate::support::seed(&dir, "s", &events);
    let at = fl_base::time::parse_iso(TS);
    let timed = shown(read_session(&dir, "s").await.unwrap());
    assert_eq!(timed, events.clone().map(|event| (event, at)));

    // The first versions wrote bare events without a time, and some without their session.
    let mut bare = answer("s", "hello");
    bare.as_object_mut().unwrap().shift_remove("sessionId");
    put(&path, format!("{}\n{bare}\n", events[0]));
    let untimed = shown(read_session(&dir, "s").await.unwrap());
    let texts: Vec<_> = untimed
        .iter()
        .map(|(event, time)| (event["type"].as_str(), *time))
        .collect();
    assert_eq!(
        texts,
        [
            (Some("session.started"), None),
            (Some("message.finished"), None)
        ]
    );
    assert!(read_session(&dir, "unknown").await.unwrap().is_empty());
    for id in ["../escape", "a/b", "", ".", ".."] {
        let error = read_session(&dir, id).await.unwrap_err();
        assert_eq!(error.message, "invalid session id");
    }
}

#[tokio::test]
async fn a_line_has_the_form_other_versions_read() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    let log = DurableEventLog::open(&path, "s").await.unwrap();
    log.append(event(started("s", "hi")), false).await.unwrap();
    log.close().await.unwrap();
    let line = read_json(&path);
    let keys: Vec<&String> = line.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["seq", "ts", "schemaVersion", "sessionId", "event"]);
    assert_eq!(line["event"], started("s", "hi"));
}

#[tokio::test]
async fn progress_with_a_fractional_retry_time_is_read() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    let progress = json!({
        "type": "task.progress",
        "sessionId": "s",
        "progress": {
            "taskId": "t", "revision": 2, "status": "running", "phase": "working", "basis": "activity",
            "rounds": 0, "check": "absent", "reviewed": false, "value": 0, "confirmed": 0,
            "at": 1_798_188_710_509_u64, "startedAt": 1_798_188_710_509_u64, "activeMs": 0,
            "attention": { "kind": "retrying", "since": 1_798_188_710_509_u64, "until": 1_798_188_711_743.5 },
        },
    });
    put(&path, format!("{}\n", envelope(1, &progress)));
    let read = read_tolerant(&path).await.unwrap();
    assert!(read.corrupt.is_empty(), "{:?}", read.corrupt);
    let event = serde_json::to_value(&read.envelopes[0].event).unwrap();
    assert_eq!(
        event["progress"]["attention"]["until"],
        json!(1_798_188_711_744_u64)
    );
}

#[tokio::test]
async fn a_forged_summary_of_a_compaction_is_not_read() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    let old = json!({ "type": "context.compacted", "sessionId": "s", "summary": "Old summary", "pruned": 0, "kept": 0 });
    let mut forged = old.clone();
    forged["contextSummary"] =
        json!({ "page": "unvalidated", "fields": { "changed": "forged success" } });
    put(
        &path,
        format!("{}\n{}\n", envelope(1, &old), envelope(2, &forged)),
    );
    let read = read_tolerant(&path).await.unwrap();
    assert_eq!(read.envelopes.len(), 1);
    assert_eq!(serde_json::to_value(&read.envelopes[0].event).unwrap(), old);
    assert_eq!(read.corrupt[0].line, 2);
}

#[tokio::test]
async fn what_a_provider_signed_comes_back_whole_and_a_key_beside_it_does_not() {
    let dir = temp_dir();
    let path = dir.join("events.jsonl");
    let natives = [
        json!({ "kind": "openai-responses", "items": [
            { "id": "rs", "type": "reasoning", "summary": [{ "type": "summary_text", "text": "Plan" }], "encrypted_content": "opaque-reasoning-content" },
            { "id": "msg", "type": "message", "role": "assistant", "phase": "commentary", "status": "completed",
              "content": [{ "type": "output_text", "text": "I will look.", "annotations": [] }] },
        ] }),
        json!({ "kind": "anthropic", "blocks": [
            { "type": "thinking", "thinking": "Inspect.", "signature": "opaque-thinking-signature" },
            { "type": "redacted_thinking", "data": "opaque-redacted-thinking" },
        ] }),
        json!({ "kind": "native", "signature": "keep-signature", "apiKey": "credential" }),
    ];
    let log = DurableEventLog::open(&path, "s").await.unwrap();
    for native in &natives {
        let mut answer = answer("s", "Checked.");
        answer["providerData"] = native.clone();
        log.append(event(answer), false).await.unwrap();
    }
    log.append(event(answer("s", "Legacy")), false)
        .await
        .unwrap();
    log.close().await.unwrap();
    assert!(!text(&path).contains("credential"));
    let events = read_tolerant(&path).await.unwrap().envelopes;
    let events = events.into_iter().map(|one| ReplayEvent {
        seq: one.seq,
        event: one.event,
    });
    let messages = serde_json::to_value(replay_messages(events.collect()).messages).unwrap();
    assert_eq!(
        (&messages[0]["providerData"], &messages[1]["providerData"]),
        (&natives[0], &natives[1])
    );
    assert_eq!(
        messages[2]["providerData"],
        json!({ "kind": "native", "signature": "keep-signature", "apiKey": "[redacted]" })
    );
    assert!(messages[3].get("providerData").is_none());
}

#[tokio::test]
async fn a_journal_that_did_not_open_can_be_opened_later() {
    let dir = temp_dir();
    let path = dir.join("chat/events.jsonl");
    fs::write(dir.join("chat"), "").unwrap();
    assert!(DurableEventLog::open(&path, "s").await.is_err());
    fs::remove_file(dir.join("chat")).unwrap();
    DurableEventLog::open(&path, "s")
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
}
