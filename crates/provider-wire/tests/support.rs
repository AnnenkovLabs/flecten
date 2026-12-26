//! Scripted answers for tests that need no socket.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_ports::{ModelProvider, ModelStream, OnRateLimit};
use fl_provider_wire::{
    ByteStream, Bytes, HeaderMap, HeaderName, HeaderValue, HttpRequest, HttpResponse,
    ProviderError, ProviderFetch,
};
use futures_util::{StreamExt, stream};

pub fn headers(list: &[(&str, &str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in list {
        let name = HeaderName::from_bytes(name.as_bytes()).expect("a header name");
        headers.insert(name, HeaderValue::from_str(value).expect("a header value"));
    }
    headers
}

pub fn body(pieces: &[&str]) -> ByteStream {
    let pieces: Vec<_> = pieces
        .iter()
        .map(|piece| Ok(Bytes::copy_from_slice(piece.as_bytes())))
        .collect();
    stream::iter(pieces).boxed()
}

pub fn answer(status: u16, list: &[(&str, &str)], text: &str) -> Result<HttpResponse> {
    Ok(HttpResponse {
        status,
        headers: headers(list),
        body: body(&[text]),
    })
}

/// A fetch that gives its answers in order.
#[derive(Default)]
pub struct Script {
    answers: Mutex<VecDeque<Result<HttpResponse>>>,
    pub requests: Mutex<Vec<HttpRequest>>,
}

impl Script {
    pub fn new(answers: impl IntoIterator<Item = Result<HttpResponse>>) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers.into_iter().collect()),
            requests: Mutex::default(),
        })
    }

    pub fn calls(&self) -> usize {
        self.requests.lock().expect("requests").len()
    }
}

impl ProviderFetch for Script {
    fn send(
        &self,
        request: HttpRequest,
        _signal: &Abort,
    ) -> BoxFuture<'static, Result<HttpResponse>> {
        self.requests.lock().expect("requests").push(request);
        let answer = self.answers.lock().expect("answers").pop_front();
        Box::pin(async move { answer.unwrap_or_else(|| Err(Error::internal("no answer is left"))) })
    }
}

type Turn = Vec<Result<ModelEvent>>;

/// A provider whose every request gets the next turn, or the last one again.
pub struct Turns {
    pub id: &'static str,
    turns: Mutex<VecDeque<Turn>>,
    pub requests: Mutex<Vec<ModelRequest>>,
}

impl Turns {
    pub fn new(id: &'static str, turns: impl IntoIterator<Item = Turn>) -> Arc<Self> {
        let turns = Mutex::new(turns.into_iter().collect());
        Arc::new(Self {
            id,
            turns,
            requests: Mutex::default(),
        })
    }

    pub fn calls(&self) -> usize {
        self.requests.lock().expect("requests").len()
    }
}

impl ModelProvider for Turns {
    fn id(&self) -> &str {
        self.id
    }

    fn model(&self) -> &str {
        "model"
    }

    fn stream(&self, request: ModelRequest, _: Abort, _: Option<OnRateLimit>) -> ModelStream {
        self.requests.lock().expect("requests").push(request);
        let mut turns = self.turns.lock().expect("turns");
        let turn = if turns.len() > 1 {
            turns.pop_front()
        } else {
            turns.front().cloned()
        };
        stream::iter(turn.unwrap_or_default()).boxed()
    }
}

pub fn text(delta: &str) -> ModelEvent {
    ModelEvent::Text {
        delta: delta.to_owned(),
    }
}

pub async fn collect(stream: ModelStream) -> Vec<Result<ModelEvent>> {
    stream.collect().await
}

pub fn detail(error: &Error) -> &ProviderError {
    ProviderError::of(error).expect("an error of the wire")
}
