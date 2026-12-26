//! A provider that answers from a closure and keeps what it was asked.

use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result};
use fl_events::Message;
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_ports::{ModelProvider, ModelStream, OnRateLimit};
use futures_util::{StreamExt, stream};
use serde_json::Value;

use super::{Gate, lock};

pub type Turn = Vec<ModelEvent>;

pub fn text(text: &str) -> Turn {
    vec![
        ModelEvent::Text { delta: text.into() },
        ModelEvent::Done {
            reason: StopReason::End,
            response: None,
        },
    ]
}

pub fn call(id: &str, name: &str, args: Value) -> Turn {
    vec![
        ModelEvent::ToolCall {
            id: id.into(),
            name: name.into(),
            args,
            extra_content: None,
        },
        ModelEvent::Done {
            reason: StopReason::ToolUse,
            response: None,
        },
    ]
}

type Answer = dyn Fn(usize, ModelRequest, Abort) -> BoxFuture<'static, Result<Turn>> + Send + Sync;

/// A model that answers with a closure, which gets the number of the request from one on.
pub struct Model {
    answer: Box<Answer>,
    requests: Mutex<Vec<ModelRequest>>,
}

impl Model {
    pub fn new<F>(answer: F) -> Arc<Self>
    where
        F: Fn(usize, ModelRequest, Abort) -> BoxFuture<'static, Result<Turn>>
            + Send
            + Sync
            + 'static,
    {
        Arc::new(Self {
            answer: Box::new(answer),
            requests: Mutex::default(),
        })
    }

    /// Answers `reply <n>` at once.
    pub fn plain() -> Arc<Self> {
        Self::new(|n, _, _| Box::pin(async move { Ok(text(&format!("reply {n}"))) }))
    }

    /// `plain`, but the first request opens `started` and then waits for `release` or a stop.
    pub fn held(started: &Gate, release: &Gate) -> Arc<Self> {
        let (started, release) = (started.clone(), release.clone());
        Self::new(move |n, _, signal| {
            let (started, release) = (started.clone(), release.clone());
            Box::pin(async move {
                if n == 1 {
                    started.cancel();
                    tokio::select! {
                        _ = release.cancelled() => {}
                        reason = signal.cancelled() => return Err(reason),
                    }
                }
                Ok(text(&format!("reply {n}")))
            })
        })
    }

    pub fn requests(&self) -> Vec<ModelRequest> {
        lock(&self.requests).clone()
    }

    /// The last message of every request without the time at its start.
    pub fn last_messages(&self) -> Vec<String> {
        let last = |request: &ModelRequest| said(request.messages.last().expect("a message"));
        self.requests().iter().map(last).collect()
    }
}

/// What a message says, without the note about its time.
pub fn said(message: &Message) -> String {
    let content = match message {
        Message::User(message) => &message.content,
        Message::Assistant(message) => &message.content,
        Message::Tool(message) => &message.content,
    };
    let end = content.rfind("\n\nMessage time: ").unwrap_or(content.len());
    content[..end].to_owned()
}

impl ModelProvider for Model {
    fn id(&self) -> &str {
        "scripted"
    }

    fn model(&self) -> &str {
        "scripted-model"
    }

    fn stream(&self, request: ModelRequest, signal: Abort, _: Option<OnRateLimit>) -> ModelStream {
        let number = {
            let mut requests = lock(&self.requests);
            requests.push(request.clone());
            requests.len()
        };
        let answer = (self.answer)(number, request, signal);
        stream::once(answer)
            .flat_map(|turn| match turn {
                Ok(turn) => stream::iter(turn.into_iter().map(Ok).collect::<Vec<_>>()),
                Err(error) => stream::iter(vec![Err(error)]),
            })
            .boxed()
    }
}
