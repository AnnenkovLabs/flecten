//! Adapters that talk to scripted answers.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::{Protocol, ProviderConfig};
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_ports::ModelProvider;
use fl_provider_protocols::{
    Warn, create_anthropic, create_gemini, create_openai_chat, create_openai_responses,
};
use fl_provider_wire::{
    Bytes, HeaderMap, HeaderName, HeaderValue, HttpRequest, HttpResponse, ProviderFetch,
    ProviderRuntime,
};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn headers<'a>(list: impl IntoIterator<Item = (&'a str, &'a str)>) -> HeaderMap {
    list.into_iter()
        .map(|(name, value)| {
            (
                HeaderName::from_bytes(name.as_bytes()).expect("a header name"),
                HeaderValue::from_str(value).expect("a header value"),
            )
        })
        .collect()
}

pub struct Answer {
    pub status: u16,
    pub headers: HeaderMap,
    pub text: String,
}

impl Answer {
    pub fn sse(text: &str) -> Self {
        Self {
            status: 200,
            headers: headers([("content-type", "text/event-stream")]),
            text: text.to_owned(),
        }
    }

    pub fn error(status: u16, text: &str) -> Self {
        Self {
            status,
            headers: HeaderMap::new(),
            text: text.to_owned(),
        }
    }
}

/// A fetch that gives its answers in order and keeps the requests.
pub struct Script {
    answers: Mutex<VecDeque<Answer>>,
    requests: Mutex<Vec<HttpRequest>>,
}

impl Script {
    pub fn new(answers: impl IntoIterator<Item = Answer>) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers.into_iter().collect()),
            requests: Mutex::default(),
        })
    }

    pub fn requests(&self) -> Vec<HttpRequest> {
        self.requests.lock().expect("requests").clone()
    }

    pub fn bodies(&self) -> Vec<Value> {
        let requests = self.requests();
        requests
            .iter()
            .map(|request| body(request).into())
            .collect()
    }
}

/// The body of a request as text.
pub fn sent(request: &HttpRequest) -> &str {
    let body = request.body.as_ref().expect("a body");
    std::str::from_utf8(body).expect("text")
}

pub fn body(request: &HttpRequest) -> serde_json::Map<String, Value> {
    serde_json::from_str(sent(request)).expect("an object")
}

impl ProviderFetch for Script {
    fn send(&self, request: HttpRequest, _: &Abort) -> BoxFuture<'static, Result<HttpResponse>> {
        self.requests.lock().expect("requests").push(request);
        let answer = self.answers.lock().expect("answers").pop_front();
        Box::pin(async move {
            let answer = answer.ok_or_else(|| Error::internal("no answer is left"))?;
            Ok(HttpResponse {
                status: answer.status,
                headers: answer.headers,
                body: stream::iter([Ok(Bytes::from(answer.text))]).boxed(),
            })
        })
    }
}

/// How a provider is set up.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    #[serde(default = "test_id")]
    pub id: String,
    pub api_key: Option<String>,
    pub account: Option<String>,
    pub config: Value,
}

fn test_id() -> String {
    "test".to_owned()
}

impl Setup {
    pub fn new(config: Value) -> Self {
        Self {
            id: test_id(),
            api_key: None,
            account: None,
            config,
        }
    }
}

pub fn adapter(setup: &Setup, fetch: Arc<Script>, warn: Warn) -> Arc<dyn ModelProvider> {
    let config: ProviderConfig =
        serde_json::from_value(setup.config.clone()).expect("a provider config");
    let protocol = config.protocol;
    let own = config.headers.iter();
    let runtime = ProviderRuntime {
        provider_id: setup.id.clone(),
        protocol,
        base_url: config.base_url.clone(),
        api_key: setup.api_key.clone(),
        account: setup.account.clone(),
        headers: headers(own.map(|(name, value)| (name.as_str(), value.as_str()))),
        fetch,
        config: Arc::new(config),
    };
    match protocol {
        Protocol::OpenaiChat => create_openai_chat(runtime, warn),
        Protocol::OpenaiResponses => create_openai_responses(runtime, warn),
        Protocol::AnthropicMessages => create_anthropic(runtime),
        Protocol::Gemini => create_gemini(runtime),
    }
}

/// What one request gave: the events, and the message of the error at its end.
pub struct Outcome {
    pub events: Vec<Value>,
    pub error: Option<String>,
}

pub async fn run(provider: &dyn ModelProvider, request: ModelRequest) -> Outcome {
    let mut stream = provider.stream(request, Abort::new(), None);
    let mut outcome = Outcome {
        events: Vec::new(),
        error: None,
    };
    while let Some(event) = stream.next().await {
        match event {
            Ok(event) => outcome.events.push(value(&event)),
            Err(error) => outcome.error = Some(error.to_string()),
        }
    }
    outcome
}

fn value(event: &ModelEvent) -> Value {
    serde_json::to_value(event).expect("an event")
}

pub fn silent() -> Warn {
    Arc::new(|_| {})
}

pub fn setup(protocol: &str, base_url: &str) -> Setup {
    Setup::new(json!({ "protocol": protocol, "baseUrl": base_url, "models": {} }))
}

/// A request that says "hi", with more fields.
pub fn request(fields: Value) -> ModelRequest {
    let mut request = json!({
        "model": "m",
        "system": "",
        "messages": [{ "role": "user", "content": "hi" }],
        "tools": [],
        "maxTokens": 32000,
    });
    let target = request.as_object_mut().expect("an object");
    target.extend(fields.as_object().expect("an object").clone());
    serde_json::from_value(request).expect("a request")
}

/// The answer to a request that reads `sse`.
pub async fn read(setup: &Setup, sse: &str, fields: Value) -> Outcome {
    let provider = adapter(setup, Script::new([Answer::sse(sse)]), silent());
    run(&*provider, request(fields)).await
}

pub fn sse(events: &[Value]) -> String {
    let frames = events.iter().map(|event| format!("data: {event}\n\n"));
    frames.collect()
}

pub fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).expect("a line of a fixture"))
}

/// The two texts from shortly before their first difference.
pub fn difference(expected: &str, actual: &str) -> Option<String> {
    if expected == actual {
        return None;
    }
    let same = expected
        .chars()
        .zip(actual.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let part = |text: &str| -> String {
        text.chars()
            .skip(same.saturating_sub(60))
            .take(200)
            .collect()
    };
    Some(format!(
        "expected ..{}\n     got ..{}",
        part(expected),
        part(actual)
    ))
}
