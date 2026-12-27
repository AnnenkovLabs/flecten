//! Recorded answers: every event of them, and how they end.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::support::{Answer, Script, Setup, adapter, headers, lines, request, run, silent};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    protocol: Option<String>,
    id: Option<String>,
    api_key: Option<String>,
    account: Option<String>,
    #[serde(default)]
    headers: Map<String, Value>,
    #[serde(default)]
    request: Map<String, Value>,
    sse: String,
    events: Vec<Value>,
    error: Option<String>,
}

fn tools() -> Value {
    json!([
        { "name": "read", "description": "Read a file", "parameters": { "type": "object" } },
        { "name": "bash", "description": "Run a command", "parameters": { "type": "object" } },
    ])
}

/// The events without the times in them.
fn timeless(mut events: Vec<Value>) -> Vec<Value> {
    for event in &mut events {
        if let Some(response) = event.get_mut("response") {
            response["durationMs"] = 0.into();
        }
        let own = event["id"]
            .as_str()
            .filter(|id| id.starts_with("call_gemini_") || id.starts_with("call_chat_"));
        if let Some((id, _)) = own.and_then(|id| id.rsplit_once('_')) {
            event["id"] = format!("{id}_0").into();
        }
    }
    events
}

async fn check(case: Case, protocol: &str) -> Option<String> {
    let protocol = case.protocol.as_deref().unwrap_or(protocol);
    let mut answer = Answer::sse(&case.sse);
    let own = case.headers.iter();
    answer.headers.extend(headers(
        own.map(|(name, value)| (name.as_str(), value.as_str().expect("text"))),
    ));
    let setup = Setup {
        id: case.id.unwrap_or_else(|| "test".to_owned()),
        api_key: case.api_key,
        account: case.account,
        config: json!({ "protocol": protocol, "baseUrl": "https://x.example", "models": {} }),
    };
    let mut fields = json!({ "tools": tools() });
    fields.as_object_mut()?.extend(case.request);
    let provider = adapter(&setup, Script::new([answer]), silent());
    let outcome = run(&*provider, request(fields)).await;
    let (expected, events) = (timeless(case.events), timeless(outcome.events));
    let problem = if outcome.error != case.error {
        format!("error {:?} instead of {:?}", outcome.error, case.error)
    } else if events != expected {
        format!("events {}\n instead of {}", json!(events), json!(expected))
    } else {
        return None;
    };
    Some(format!("{}: {problem}", case.name))
}

async fn check_all(fixture: &str, protocol: &str) {
    let mut problems = Vec::new();
    for line in lines(fixture) {
        problems.extend(check(serde_json::from_value(line).expect("a case"), protocol).await);
    }
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}

#[tokio::test]
async fn chat() {
    check_all(include_str!("fixtures/chat-streams.jsonl"), "openai-chat").await;
}

#[tokio::test]
async fn responses() {
    let fixture = include_str!("fixtures/responses-streams.jsonl");
    check_all(fixture, "openai-responses").await;
}

#[tokio::test]
async fn anthropic() {
    let fixture = include_str!("fixtures/anthropic-streams.jsonl");
    check_all(fixture, "anthropic-messages").await;
}

#[tokio::test]
async fn gemini() {
    check_all(include_str!("fixtures/gemini-streams.jsonl"), "gemini").await;
}

/// Broken and unusual answers over all four protocols.
#[tokio::test]
async fn mixed() {
    check_all(include_str!("fixtures/mixed-streams.jsonl"), "openai-chat").await;
}
