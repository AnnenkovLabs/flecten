//! What a request consists of: a start that stays the same, and what belongs to it alone.

use std::sync::{Arc, Mutex};

use fl_base::{BoxFuture, Result};
use fl_context::dictionary::DictionaryRuntime;
use fl_events::event::UsageSource;
use fl_events::memory::{
    MemoryReconciliation, MemoryReconciliationResult, MemoryRecord, MemoryWrite,
};
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::{EventKind, Message};
use fl_memory::{MemoryRuntime, MemoryRuntimeOptions};
use fl_ports::testing::FakeTool;
use fl_ports::{DictionaryPort, MemoryPort, ResponseFormat, SteeringMessage};
use fl_proto::dictionary::{DictionaryRecord, DictionarySource};
use fl_provider_wire::{Origin, ProviderError, TransportReason};
use serde_json::json;

use crate::recovery::policy;
use crate::support::{Chat, breaks, call, calls, chat, done, receipt, says, text};

struct Words(Vec<DictionaryRecord>);

impl DictionaryPort for Words {
    fn list(&self) -> BoxFuture<'_, Result<Vec<DictionaryRecord>>> {
        let words = self.0.clone();
        Box::pin(async move { Ok(words) })
    }
}

struct Memories(Vec<MemoryRecord>);

impl MemoryPort for Memories {
    fn list(&self) -> BoxFuture<'_, Result<Vec<MemoryRecord>>> {
        let records = self.0.clone();
        Box::pin(async move { Ok(records) })
    }
    fn put(&self, _: MemoryWrite) -> BoxFuture<'_, Result<MemoryRecord>> {
        unreachable!()
    }
    fn forget<'a>(&'a self, _: &'a str, _: u64) -> BoxFuture<'a, Result<MemoryRecord>> {
        unreachable!()
    }
    fn reconcile(
        &self,
        _: MemoryReconciliation,
    ) -> BoxFuture<'_, Result<MemoryReconciliationResult>> {
        unreachable!()
    }
}

fn dictionary(chat: &mut Chat) {
    let word = |id: &str, term: &str, definition: &str| DictionaryRecord {
        id: id.to_owned(),
        term: term.to_owned(),
        aliases: Vec::new(),
        definition: definition.to_owned(),
        category: "test".to_owned(),
        clarification: None,
        sources: Vec::new(),
        source: Some(DictionarySource::Public),
        revision: None,
    };
    let words = vec![
        word("glass", "Liquid Glass", "A material that bends light."),
        word("vibe", "Vibe coding", "Programming by talking."),
    ];
    let prompt = &chat.run.prompt;
    let runtime = DictionaryRuntime::new(Arc::new(Words(words)), prompt, Vec::new());
    chat.run.options.dictionary = Some(Arc::new(tokio::sync::Mutex::new(runtime)));
}

fn terms(messages: &[Message]) -> Vec<&Message> {
    let is_ephemeral = |message: &&Message| message.as_user().is_some_and(|user| user.ephemeral);
    messages.iter().filter(is_ephemeral).collect()
}

fn look() -> FakeTool {
    FakeTool::new("look", "Vibe coding is mentioned here")
}

#[tokio::test]
async fn every_request_starts_with_the_one_before() {
    let turns = vec![
        calls(vec![call("1", "look", json!({}))]),
        calls(vec![call("2", "look", json!({}))]),
        says("<summary>x</summary>"),
    ];
    let mut chat = chat(turns, vec![look()]);
    dictionary(&mut chat);
    chat.go().await.unwrap();
    let requests = chat.provider.requests();
    for pair in requests.windows(2) {
        assert_eq!(pair[0].system, pair[1].system);
        assert_eq!(pair[0].tools, pair[1].tools);
        assert_eq!(pair[0].prompt_cache_key, pair[1].prompt_cache_key);
        assert!(pair[1].messages.starts_with(&pair[0].messages));
    }
}

#[tokio::test]
async fn terms_stand_behind_the_history_of_one_request_only() {
    let turns = vec![
        calls(vec![call("1", "look", json!({}))]),
        says("<summary>x</summary>"),
    ];
    let mut chat = chat(turns, vec![look()]);
    chat.run.prompt = "Use Liquid Glass".to_owned();
    dictionary(&mut chat);
    let result = chat.go().await.unwrap();
    for request in chat.provider.requests() {
        let terms = terms(&request.messages);
        assert_eq!(terms.len(), 1);
        assert_eq!(request.messages.last(), Some(terms[0]));
        assert!(terms[0].content().contains("A material that bends light."));
        // The output of a tool asks for no terms.
        assert!(!terms[0].content().contains("Programming by talking."));
    }
    assert!(terms(&result.messages).is_empty());
}

#[tokio::test]
async fn a_message_on_the_way_brings_its_terms() {
    let turns = vec![
        calls(vec![call("1", "look", json!({}))]),
        says("<summary>x</summary>"),
    ];
    let mut chat = chat(turns, vec![FakeTool::new("look", "seen")]);
    chat.run.prompt = "Use Liquid Glass".to_owned();
    dictionary(&mut chat);
    let count = Mutex::new(0);
    chat.run.options.take_steering = Some(Arc::new(move || {
        let mut count = count.lock().unwrap();
        *count += 1;
        let messages = (*count == 2).then(|| SteeringMessage {
            text: "and vibe coding".to_owned(),
            ..SteeringMessage::default()
        });
        Box::pin(async move { Ok(messages.into_iter().collect()) })
    }));
    chat.go().await.unwrap();
    let requests = chat.provider.requests();
    let last = requests[1].messages.last().unwrap().content();
    assert!(last.contains("A material that bends light."));
    assert!(last.contains("Programming by talking."));
}

#[tokio::test]
async fn memories_are_told_once_although_the_first_request_failed() {
    let lost = ProviderError {
        retryable: true,
        ..ProviderError::new(Origin::Transport(TransportReason::Network))
    };
    let turns = vec![
        breaks(lost.error("disconnected")),
        says("<summary>x</summary>"),
    ];
    let mut chat = chat(turns, vec![]);
    chat.run.retry = policy();
    let record = json!({
        "id": "m1", "key": "k/m1", "kind": "context", "summary": "Tests run with bun",
        "content": "Run bun test.", "reason": "r", "cues": [], "priority": "normal",
        "sources": [{"sessionId": "old", "role": "user", "quote": "q",
            "digest": "a".repeat(64), "reference": "user:0"}],
        "revision": 1, "status": "active",
        "createdAt": "2026-12-01T10:00:00.000Z", "updatedAt": "2026-12-01T10:00:00.000Z"
    });
    let options = MemoryRuntimeOptions {
        port: Arc::new(Memories(vec![serde_json::from_value(record).unwrap()])),
        automatic_read: None,
        automatic_write: None,
        session_id: "s".to_owned(),
        system: String::new(),
        messages: chat.run.options.history.reader(),
        secrets: Vec::new(),
    };
    chat.run.options.memory = Some(MemoryRuntime::new(options));
    let result = chat.go().await.unwrap();
    let is_memory = |message: &&Message| {
        message
            .as_user()
            .is_some_and(|user| user.memory_references.is_some())
    };
    for request in chat.provider.requests() {
        assert_eq!(request.messages.iter().filter(is_memory).count(), 1);
    }
    assert_eq!(result.messages.iter().filter(is_memory).count(), 1);
    let told = |event: &EventKind| matches!(event, EventKind::MemoryContext(_));
    assert_eq!(chat.events().iter().filter(|event| told(event)).count(), 1);
}

#[tokio::test]
async fn the_answer_fits_into_what_the_provider_counted() {
    let turns = vec![
        vec![
            call("1", "look", json!({})),
            receipt(90_000, 100),
            done(StopReason::ToolUse),
        ],
        vec![text("ok"), done(StopReason::End)],
    ];
    let mut chat = chat(turns, vec![FakeTool::new("look", "seen")]);
    chat.run.options.base.max_tokens = 20_000;
    chat.run.options.response_format = Some(ResponseFormat::Conversation);
    chat.go().await.unwrap();
    let requests = chat.provider.requests();
    assert_eq!(requests[0].max_tokens, 20_000);
    assert!(
        requests[1].max_tokens < 10_000,
        "{}",
        requests[1].max_tokens
    );
    let used: Vec<u64> = chat
        .events()
        .into_iter()
        .filter_map(|event| match event {
            EventKind::ContextUsage {
                used,
                source: UsageSource::Provider,
                ..
            } => Some(used),
            _ => None,
        })
        .collect();
    assert_eq!(used, [90_100]);
}

#[tokio::test]
async fn the_meter_shows_the_last_request_and_not_the_sum() {
    let look = |id: &str| {
        vec![
            call(id, "look", json!({})),
            receipt(40_000, 0),
            done(StopReason::ToolUse),
        ]
    };
    let mut chat = chat(
        vec![look("1"), look("2"), says("<summary>x</summary>")],
        vec![FakeTool::new("look", "seen")],
    );
    chat.run.options.turn_meter = true;
    let result = chat.go().await.unwrap();
    let results: Vec<&str> = result
        .messages
        .iter()
        .filter(|m| m.as_tool().is_some())
        .map(|m| m.content())
        .collect();
    assert!(
        results[1].contains("[meter: ctx 40.0k/100k | cache 0% | "),
        "{}",
        results[1]
    );
    assert!(results[1].contains("| step 2]"));
}

#[tokio::test]
async fn a_chat_is_told_when_another_model_goes_on() {
    let route = || ModelEvent::Route {
        provider: "spare".into(),
        model: "spare-1".into(),
        reason: "overloaded".into(),
    };
    let chat = chat(
        vec![vec![Ok(route()), text("Hi"), done(StopReason::End)]],
        Vec::new(),
    );
    chat.go().await.unwrap();
    let told = chat.events().into_iter().find_map(|event| match event {
        EventKind::ModelFallback {
            provider,
            model,
            reason,
        } => Some((provider, model, reason)),
        _ => None,
    });
    assert_eq!(
        told,
        Some(("spare".into(), "spare-1".into(), "overloaded".into()))
    );
}
