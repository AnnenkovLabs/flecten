//! Recorded requests: the address, the headers, and the body byte by byte.

use std::sync::{Arc, Mutex};

use fl_base::json::stringify;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::support::{Answer, Script, Setup, adapter, difference, lines, run, sent};

#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(flatten)]
    setup: Setup,
    request: Value,
    sent: Sent,
}

#[derive(Deserialize)]
struct Sent {
    url: String,
    headers: Map<String, Value>,
    body: Value,
    #[serde(default)]
    warnings: Vec<String>,
}

async fn check(case: Case) -> Vec<String> {
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let heard = warnings.clone();
    let warn = Arc::new(move |text: &str| heard.lock().expect("warnings").push(text.to_owned()));
    let fetch = Script::new([Answer::error(400, "no")]);
    let provider = adapter(&case.setup, fetch.clone(), warn);
    let request = serde_json::from_value(case.request).expect("a request");
    let outcome = run(&*provider, request).await;
    let requests = fetch.requests();
    let [request] = requests.as_slice() else {
        return vec![format!("{}: {:?}", case.name, outcome.error)];
    };
    let headers: Map<String, Value> = request
        .headers
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_str().expect("text").into()))
        .collect();
    let mut problems = Vec::new();
    if request.url != case.sent.url {
        problems.push(format!("url {} instead of {}", request.url, case.sent.url));
    }
    if headers != case.sent.headers {
        problems.push(format!(
            "headers {headers:?}\n instead of {:?}",
            case.sent.headers
        ));
    }
    problems.extend(difference(&stringify(&case.sent.body), sent(request)));
    let warnings = warnings.lock().expect("warnings");
    if *warnings != case.sent.warnings {
        problems.push(format!(
            "warnings {warnings:?}\n instead of {:?}",
            case.sent.warnings
        ));
    }
    let name = case.name;
    problems
        .into_iter()
        .map(|problem| format!("{name}: {problem}"))
        .collect()
}

async fn check_all(fixture: &str) {
    let fixture = fixture.replace("/VERSION", concat!("/", env!("CARGO_PKG_VERSION")));
    let mut problems = Vec::new();
    for line in lines(&fixture) {
        problems.extend(check(serde_json::from_value(line).expect("a case")).await);
    }
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}

#[tokio::test]
async fn chat() {
    check_all(include_str!("fixtures/chat-requests.jsonl")).await;
}

#[tokio::test]
async fn responses() {
    check_all(include_str!("fixtures/responses-requests.jsonl")).await;
}

#[tokio::test]
async fn anthropic() {
    check_all(include_str!("fixtures/anthropic-requests.jsonl")).await;
}

#[tokio::test]
async fn gemini() {
    check_all(include_str!("fixtures/gemini-requests.jsonl")).await;
}

/// Caching, replays, attachments and schemas over all four protocols.
#[tokio::test]
async fn mixed() {
    check_all(include_str!("fixtures/mixed-requests.jsonl")).await;
}
