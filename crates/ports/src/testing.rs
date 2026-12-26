//! Fakes for the tests of crates above. Production code never uses them.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_events::{ToolResult, Usage};
use futures_util::stream::{self, StreamExt};
use serde_json::Value;

use crate::{
    ExternalFileChange, ModelProvider, ModelStream, OnRateLimit, ReadState, ReadTracker,
    SessionOptions, ShownRange, Tool, ToolContext, ToolLimits, ToolRegistry, ToolSpec,
};

/// Limits with the defaults of the settings.
pub fn tool_limits() -> ToolLimits {
    ToolLimits {
        max_output_bytes: 50_000,
        max_output_lines: 2000,
        bash_timeout: Duration::from_secs(120),
        read_limit_lines: 2000,
    }
}

/// A context for the session `test` in a folder, with its logs in `<cwd>/logs` and no other port.
pub fn tool_context(cwd: &Path) -> ToolContext {
    ToolContext::new(
        "test",
        cwd,
        &cwd.join("logs"),
        tool_limits(),
        Arc::new(MemoryReads::default()),
        Abort::new(),
    )
}

/// Options of a chat without any port, with its logs in `<cwd>/logs`.
pub fn session_options(
    cwd: &Path,
    provider: Arc<dyn ModelProvider>,
    tools: Arc<dyn ToolRegistry>,
) -> SessionOptions {
    SessionOptions::bare(cwd, provider, tools, "Test".into(), tool_limits())
}

/// A read tracker that compares whole contents.
#[derive(Default)]
pub struct MemoryReads(Mutex<BTreeMap<String, String>>);

impl MemoryReads {
    fn files(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ReadTracker for MemoryReads {
    fn record(&self, path: &str, content: &str) {
        self.files().insert(path.into(), content.into());
    }

    fn forget(&self, path: &str) {
        self.files().remove(path);
    }

    fn clear(&self) {
        self.files().clear();
    }

    fn clear_shown(&self) {}

    fn mark_instruction_seen(&self, _path: &str) -> bool {
        true
    }

    fn recent_paths(&self, limit: usize) -> Vec<String> {
        self.files().keys().take(limit).cloned().collect()
    }

    fn detect_external_changes(&self, _limit: usize) -> BoxFuture<'_, Vec<ExternalFileChange>> {
        Box::pin(async { Vec::new() })
    }

    fn was_read(&self, path: &str) -> bool {
        self.files().contains_key(path)
    }

    fn verify(&self, path: &str, content: &str) -> ReadState {
        match self.files().get(path) {
            None => ReadState::Unread,
            Some(known) if known == content => ReadState::Current,
            Some(_) => ReadState::Changed,
        }
    }

    fn mark_symbol_shown(&self, _range: ShownRange<'_>, _body: &str) -> bool {
        false
    }

    fn was_range_shown(&self, _range: ShownRange<'_>, _content: &str) -> bool {
        false
    }

    fn mark_range_shown(&self, _range: ShownRange<'_>, _content: &str) {}
}

/// What a fake tool answers.
pub type Answer =
    Arc<dyn Fn(Value, ToolContext) -> BoxFuture<'static, Result<ToolResult>> + Send + Sync>;

/// A tool made of a schema and a closure.
#[derive(Clone)]
pub struct FakeTool {
    pub spec: ToolSpec,
    pub answer: Answer,
}

impl FakeTool {
    /// A tool that takes any object and answers with a text.
    pub fn new(name: &str, output: &str) -> Self {
        let output = output.to_owned();
        let parameters = JsonObject::from_iter([("type".to_owned(), Value::from("object"))]);
        Self {
            spec: ToolSpec::new(name, "A tool for tests.", parameters),
            answer: Arc::new(move |_, _| {
                let result = ToolResult::ok(output.clone());
                Box::pin(async move { Ok(result) })
            }),
        }
    }
}

impl Tool for FakeTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        (self.answer)(args, context)
    }
}

/// The events of one answer.
pub type Turn = Vec<Result<ModelEvent>>;

/// An answer in text.
pub fn text_turn(text: &str) -> Turn {
    vec![
        Ok(ModelEvent::Text { delta: text.into() }),
        Ok(usage()),
        Ok(done(StopReason::End)),
    ]
}

/// An answer that calls tools: names with arguments. The ids are `call_<n>`, counted from `first`.
pub fn tool_turn(first: usize, calls: &[(&str, Value)]) -> Turn {
    let calls = calls.iter().enumerate().map(|(index, (name, args))| {
        Ok(ModelEvent::ToolCall {
            id: format!("call_{}", first + index),
            name: (*name).to_owned(),
            args: args.clone(),
            extra_content: None,
        })
    });
    calls
        .chain([Ok(usage()), Ok(done(StopReason::ToolUse))])
        .collect()
}

fn usage() -> ModelEvent {
    let usage = Usage {
        input: 10,
        output: 5,
        ..Usage::default()
    };
    ModelEvent::Usage {
        provider: None,
        model: None,
        attempt_id: None,
        usage,
    }
}

fn done(reason: StopReason) -> ModelEvent {
    ModelEvent::Done {
        reason,
        response: None,
    }
}

/// A provider that plays turns in order and keeps the requests. Past the last turn it fails.
#[derive(Default)]
pub struct ScriptedProvider {
    turns: Mutex<VecDeque<Turn>>,
    requests: Mutex<Vec<ModelRequest>>,
}

impl ScriptedProvider {
    pub fn new(turns: Vec<Turn>) -> Arc<Self> {
        Arc::new(Self {
            turns: Mutex::new(turns.into()),
            requests: Mutex::default(),
        })
    }

    /// Adds an answer at the end.
    pub fn push(&self, turn: Turn) {
        self.turns
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(turn);
    }

    /// The requests so far.
    pub fn requests(&self) -> Vec<ModelRequest> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl ModelProvider for ScriptedProvider {
    fn id(&self) -> &str {
        "scripted"
    }

    fn model(&self) -> &str {
        "scripted-model"
    }

    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        _on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        let turn = self
            .turns
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let events =
            turn.unwrap_or_else(|| vec![Err(Error::internal("The script has no more turns."))]);
        stream::iter(events)
            .map(move |event| signal.check().and(event))
            .boxed()
    }
}
