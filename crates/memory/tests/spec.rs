use std::sync::Arc;

use fl_events::memory_command::{MemoryCommand, MemoryLevel};
use fl_events::{Message, UserMessage};
use fl_memory::{
    MemoryRuntime, MemoryRuntimeOptions, memory_body, memory_delivery, memory_index, visible_memory,
};
use fl_ports::MemoryRuntime as _;
use serde_json::{Value, json};

use crate::support::{Port, history, human, record, runtime};

const WORDS: &str = "Always answer in one short paragraph.";

fn candidate(extra: Value) -> Value {
    let mut value = json!({
        "key": "style/answers", "summary": "Short answers", "content": "Answer briefly.",
        "reason": "asked", "evidence": [{"role": "user", "quote": WORDS}]
    });
    for (key, field) in extra.as_object().into_iter().flatten() {
        value[key] = field.clone();
    }
    value
}

fn denied(port: Arc<Port>, read: bool, write: bool) -> MemoryRuntime {
    let gate =
        |open: bool| -> fl_memory::MemoryGate { Arc::new(move || Box::pin(async move { open })) };
    MemoryRuntime::new(MemoryRuntimeOptions {
        port,
        automatic_read: Some(gate(read)),
        automatic_write: Some(gate(write)),
        session_id: "s1".to_owned(),
        system: String::new(),
        messages: history(vec![human(WORDS)]),
        secrets: Vec::new(),
    })
}

#[tokio::test]
async fn completion_saves_its_candidates_only_with_evidence_and_permission() {
    // Candidates that come with `done` or a summary name everything; only `save` has defaults.
    let full = |extra: Value| {
        let mut value = candidate(extra);
        value["kind"] = "preference".into();
        value["priority"] = "normal".into();
        value["expectedRevision"] = 0.into();
        value
    };
    let port = Arc::new(Port::default());
    let memory = runtime(port.clone(), vec![human(WORDS)]);
    let invented = json!([full(
        json!({"evidence": [{"role": "user", "quote": "never said at all"}]})
    )]);
    assert!(!memory.finish(invented).await.ok);
    let refused = denied(port.clone(), true, false)
        .finish(json!([full(json!({}))]))
        .await;
    let error = refused.error.unwrap();
    assert!(error.contains("write policy"), "{error}");
    assert!(port.records.lock().unwrap().is_empty());

    let saved = memory.finish(json!([full(json!({}))])).await;
    assert!(
        saved.output.contains("Answer briefly."),
        "{:?}",
        saved.error
    );
    assert_eq!(saved.data.unwrap()["memoryReferences"][0]["level"], "full");
}

#[tokio::test]
async fn a_failed_checkpoint_is_told_once_even_without_recall() {
    let port = Arc::new(Port::default());
    let memory = denied(port.clone(), false, false);
    let full = json!({"kind": "preference", "priority": "normal", "expectedRevision": 0});
    let error = memory
        .capture(json!([candidate(full)]), &[], &[])
        .await
        .unwrap_err();
    memory.checkpoint_failed(&error);
    let notice = memory.refresh(1200).await.unwrap();
    assert!(notice.text.starts_with("Memory checkpoint failed:"));
    assert!(notice.references.is_empty());
    assert_eq!(memory.refresh(1200).await, None);
    assert!(port.records.lock().unwrap().is_empty());
}

#[test]
fn a_new_record_gets_defaults_and_an_update_does_not() {
    let save = |extra| {
        let mut value = candidate(extra);
        value["operation"] = "save".into();
        MemoryCommand::parse(value)
    };
    let Ok(MemoryCommand::Save(new)) = save(json!({})) else {
        panic!("a fact without kind, priority, revision or cues is accepted");
    };
    assert_eq!((new.kind.as_str(), new.expected_revision), ("context", 0));
    assert!(new.cues.is_empty());
    assert!(save(json!({"expectedRevision": 1})).is_err());
    let unrevised = json!({"operation": "forget", "id": "m1"});
    assert!(MemoryCommand::parse(unrevised).is_err());
    let extra = json!({"operation": "list", "summary": "s"});
    assert!(MemoryCommand::parse(extra).is_err());

    // The example the model is shown must be one the tool accepts.
    let tool = fl_base::schema!("tools/memory.json");
    let tool: Value = serde_json::from_str(&tool).unwrap();
    let text = tool["description"].as_str().unwrap();
    let example = text.split("```json\n").nth(1).unwrap();
    let example = example.split("\n```").next().unwrap();
    assert!(MemoryCommand::parse(serde_json::from_str(example).unwrap()).is_ok());
}

#[tokio::test]
async fn browses_topics_pages_and_batches_without_repeating_bodies() {
    let port = Arc::new(Port::default());
    for index in 0..25 {
        let topics = if index == 24 {
            json!({})
        } else {
            json!({"topics": [format!("Topic {index:02}")]})
        };
        port.records
            .lock()
            .unwrap()
            .push(record(&format!("m{index}"), topics));
    }
    let gone = json!({"expiresAt": "2000-01-01T00:00:00.000Z"});
    port.records.lock().unwrap().push(record("old", gone));
    let memory = runtime(port.clone(), Vec::new());
    for (cursor, expected) in [
        (0, "Next cursor: 12."),
        (12, "Next cursor: 24."),
        (24, "`Uncategorized`"),
    ] {
        let page = memory
            .execute(json!({"operation": "topics", "cursor": cursor}))
            .await;
        assert!(page.output.contains(expected), "{}", page.output);
    }
    let loose = memory
        .execute(json!({"operation": "list", "topic": "Uncategorized"}))
        .await;
    assert!(loose.output.starts_with("1 matching records."));
    assert!(loose.output.contains("`m24`"));
    assert!(
        !memory
            .execute(json!({"operation": "read", "id": "old"}))
            .await
            .ok
    );

    let both = json!({"operation": "read", "ids": ["m1", "m2"]});
    let first = memory.execute(both.clone()).await;
    assert!(first.output.contains("body of m1") && first.output.contains("body of m2"));
    let references =
        serde_json::from_value(first.data.unwrap()["memoryReferences"].clone()).unwrap();
    let seen = Message::User(Box::new(UserMessage {
        synthetic: true,
        memory_references: Some(references),
        ..UserMessage::default()
    }));
    let again = runtime(port, vec![seen]).execute(both).await;
    assert!(again.output.contains("already fully visible"));
    assert!(!again.output.contains("body of m1"));
}

#[test]
fn delivery_stays_within_its_budget_and_skips_what_is_already_said() {
    let many: Vec<_> = (0..40)
        .map(|index| record(&format!("m{index}"), json!({"summary": "a".repeat(200)})))
        .collect();
    let delivery = memory_delivery(&many, &[], "s1", "", 1200).unwrap();
    assert!(delivery.references.len() < 40);
    assert!(delivery.text.len() < 5000);

    // The record rests on the words "q", which are still in this conversation.
    let mut rested = many[0].clone();
    rested.sources[0].digest = fl_memory::memory_digest("q");
    assert_eq!(
        memory_delivery(&[rested], &[human("q")], "s1", "", 1200),
        None
    );

    // What was withdrawn stays withdrawn: the newest reference of a record counts.
    let withdrawn = Message::User(Box::new(UserMessage {
        memory_references: Some(vec![fl_events::memory_command::MemoryReference {
            id: "gone".to_owned(),
            revision: 3,
            level: MemoryLevel::Invalidated,
        }]),
        ..UserMessage::default()
    }));
    assert_eq!(
        visible_memory(std::slice::from_ref(&withdrawn))[0].level,
        MemoryLevel::Invalidated
    );
    assert!(fl_memory::stale_memory_references(&[], &[withdrawn]).is_empty());
}

#[test]
fn a_record_shows_its_age_and_an_expiry_only_when_it_has_one() {
    let found = record("m1", json!({"updatedAt": "2026-12-18T12:00:00.000Z"}));
    assert!(memory_index(&found).contains("updated 2026-12-18"));
    let body = memory_body(&found);
    assert!(body.contains("- Created: `2026-12-01 "));
    assert!(body.contains("- Updated: `2026-12-18 "));
    assert!(!body.contains("- Expires:"));
    let ends = record("m2", json!({"expiresAt": "2027-01-01T12:00:00.000Z"}));
    assert!(memory_body(&ends).contains("- Expires: `2027-01-01 "));
}
