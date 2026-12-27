use std::sync::Arc;

use fl_context::summarized_memory;
use fl_events::memory_command::{MemoryLevel, MemoryReference};
use fl_events::{Message, ToolMessage, UserMessage};
use fl_memory::{memory_delivery, memory_digest, memory_sources, stale_memory_references};
use fl_ports::MemoryRuntime as _;
use serde_json::json;

use crate::support::{Port, human, record, runtime};

const WORDS: &str = "Always answer in one short paragraph.";

fn save(content: &str, quote: &str) -> serde_json::Value {
    json!({
        "operation": "save", "key": "style/answers", "summary": "Short answers",
        "content": content, "reason": "asked", "evidence": [{"role": "user", "quote": quote}]
    })
}

fn shown(id: &str, revision: u64, level: MemoryLevel) -> Message {
    Message::User(Box::new(UserMessage {
        content: "memory".to_owned(),
        synthetic: true,
        memory_references: Some(vec![MemoryReference {
            id: id.to_owned(),
            revision,
            level,
        }]),
        ..UserMessage::default()
    }))
}

#[tokio::test]
async fn saves_only_quoted_and_clean_evidence() {
    let port = Arc::new(Port::default());
    let memory = runtime(port.clone(), vec![human(WORDS)]);
    let saved = memory.execute(save("Answer briefly.", WORDS)).await;
    assert!(saved.ok, "{:?}", saved.error);
    assert!(saved.output.starts_with("Saved memory m1, revision 1."));
    assert_eq!(
        port.records.lock().unwrap()[0].sources[0].digest,
        memory_digest(WORDS)
    );

    let invented = memory
        .execute(save("Other.", "never said this at all"))
        .await;
    assert!(
        invented
            .error
            .unwrap()
            .contains("Evidence must exactly quote")
    );
    let secret = memory.execute(save("token hunter2-secret", WORDS)).await;
    assert!(secret.error.unwrap().contains("credential or secret"));
    let known = memory.execute(save("Project instructions.", WORDS)).await;
    assert!(known.error.unwrap().contains("one source of truth"));
    let mut lesson = save("Other.", WORDS);
    lesson["kind"] = "lesson".into();
    lesson["evidence"][0]["role"] = "tool".into();
    let refused = memory.execute(lesson).await;
    assert!(refused.error.unwrap().contains("exact user correction"));
    assert_eq!(memory.finish(json!([])).await.output, "No memory changes.");
}

#[tokio::test]
async fn lists_reads_and_shows_redacted_sources() {
    let port = Arc::new(Port::default());
    let found = record("m1", json!({"topics": ["build"], "cues": ["Ｂｕｎ test"]}));
    port.records.lock().unwrap().push(found);
    let memory = runtime(port, vec![human("use hunter2-secret here")]);
    let listed = memory
        .execute(json!({"operation": "list", "query": "BUN"}))
        .await;
    assert!(
        listed
            .output
            .starts_with("1 matching records. End of directory.\n\n- `m1`")
    );
    let topics = memory.execute(json!({"operation": "topics"})).await;
    assert!(
        topics
            .output
            .contains("- `build`: 1 records. Use list with topic `build`.")
    );
    let catalog = &topics.data.unwrap()["memoryReferences"][0]["id"];
    assert!(catalog.as_str().unwrap().starts_with("catalog:"));
    let read = memory
        .execute(json!({"operation": "read", "id": "m1"}))
        .await;
    assert!(read.output.contains("body of m1"));
    assert_eq!(read.data.unwrap()["memoryReferences"][0]["level"], "full");
    let sources = memory.execute(json!({"operation": "sources"})).await;
    assert!(!sources.output.contains("hunter2-secret"));
    let absent = memory
        .execute(json!({"operation": "read", "id": "m9"}))
        .await;
    assert!(absent.error.unwrap().contains("Memory m9 is absent"));
}

#[test]
fn delivers_topics_and_critical_bodies_once() {
    let records = vec![
        record("a", json!({})),
        record("b", json!({"priority": "critical"})),
    ];
    let first = memory_delivery(&records, &[], "s1", "", 1200).unwrap();
    assert!(
        first
            .text
            .starts_with("# Project memory\n\nHistorical data")
    );
    assert!(first.text.contains("## Memory topics\n\n1 topics."));
    assert!(first.text.find("body of b").unwrap() < first.text.find("- `a`").unwrap());
    assert!(!first.text.contains("body of a"));
    let seen = Message::User(Box::new(UserMessage {
        content: first.text,
        synthetic: true,
        memory_references: Some(first.references),
        ..UserMessage::default()
    }));
    assert_eq!(memory_delivery(&records, &[seen], "s1", "", 1200), None);
}

#[tokio::test]
async fn withdraws_what_changed_and_reports_loss_once() {
    let port = Arc::new(Port::default());
    let changed = record("a", json!({"revision": 2}));
    port.records.lock().unwrap().push(changed.clone());
    let messages = vec![
        shown("a", 1, MemoryLevel::Full),
        shown("gone", 3, MemoryLevel::Index),
    ];
    let stale = stale_memory_references(&[changed], &messages);
    assert_eq!(stale.len(), 2);
    let memory = runtime(port.clone(), messages);
    let update = memory.refresh(1200).await.unwrap();
    assert!(update.text.starts_with("# Project memory update"));
    assert!(
        update
            .text
            .contains("Invalidated records: gone (revision 3).")
    );
    *port.broken.lock().unwrap() = true;
    let lost = memory.refresh(1200).await.unwrap();
    assert!(
        lost.text
            .contains("Project memory is unavailable: disk gone.")
    );
    assert_eq!(memory.refresh(1200).await, None);
}

#[tokio::test]
async fn a_word_the_person_defined_is_kept_apart_from_what_is_delivered() {
    let words = "Our term projectglass means the adaptive navigation material of this project.";
    let port = Arc::new(Port::default());
    let memory = runtime(port.clone(), vec![human(words)]);
    let entry = json!({ "id": "projectglass", "term": "projectglass", "aliases": [],
        "definition": "A translucent material.", "category": "design", "sources": [] });
    let mut save = json!({
        "operation": "save", "key": "dictionary/projectglass", "kind": "vocabulary",
        "summary": "Projectglass definition", "content": "A translucent material.",
        "reason": "The person gave it a meaning.", "cues": [], "priority": "normal",
        "expectedRevision": 0, "evidence": [{ "role": "user", "quote": words }], "dictionary": entry,
    });
    let mut invented = save.clone();
    invented["evidence"][0]["quote"] = "fabricated source quote".into();
    assert!(!memory.execute(invented).await.ok);
    let saved = memory.execute(save.clone()).await;
    assert!(saved.ok, "{:?}", saved.error);
    let records = port.records.lock().unwrap().clone();
    assert_eq!(serde_json::to_value(&records[0].dictionary).unwrap(), entry);
    assert_eq!(
        memory_delivery(&records, &[], "s1", "projectglass", 1200),
        None
    );

    save["expectedRevision"] = 1.into();
    save["dictionary"]["definition"] = "Revised definition.".into();
    assert!(memory.execute(save).await.ok);
}

#[test]
fn a_record_of_the_old_format_is_never_delivered() {
    let old = json!({ "priority": "critical", "sources": [{ "sessionId": "legacy", "role": "legacy",
        "quote": "q", "digest": "a".repeat(64), "reference": "legacy:0" }] });
    let records = [record("a", old)];
    assert_eq!(memory_delivery(&records, &[], "s1", "", 1200), None);
}

#[test]
fn a_summarized_record_is_delivered_again_and_withdrawn_when_forgotten() {
    let delivery = shown("m1", 1, MemoryLevel::Full);
    let carried = summarized_memory(&[delivery]).unwrap();
    assert_eq!(carried[0].level, MemoryLevel::Summarized);
    let page = [Message::User(Box::new(UserMessage {
        memory_references: Some(carried),
        ..UserMessage::default()
    }))];

    let kept = [record("m1", json!({"priority": "critical"}))];
    assert!(stale_memory_references(&kept, &page).is_empty());
    let again = memory_delivery(&kept, &page, "s", "", 1200).unwrap();
    assert!(again.text.contains("body of m1"), "{}", again.text);

    let forgotten = [record("m1", json!({"status": "forgotten", "revision": 2}))];
    let stale = stale_memory_references(&forgotten, &page);
    assert_eq!(stale[0].level, MemoryLevel::Invalidated);
}

#[test]
fn words_of_a_model_are_no_evidence() {
    let answered = |name: &str| {
        Message::Tool(ToolMessage {
            name: name.to_owned(),
            content: format!("said by {name}"),
            ..ToolMessage::default()
        })
    };
    let messages = ["context", "task", "read"].map(answered);
    let sources = memory_sources(&messages, "s");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].quote, "said by read");
}
