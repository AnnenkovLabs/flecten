//! Subagents without a model: a test decides when each of them ends and what it answers.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::{BoxFuture, Result};
use fl_delegation::subagents::{
    CreateSubagentRuntimeOptions, SubagentRuntime, SubagentTasks, create_subagent_runtime,
};
use fl_events::event::EventKind;
use fl_events::provider::ToolSchema;
use fl_events::subagent::{SubagentBudget, SubagentChildResult, SubagentSpec, SubagentUsage};
use fl_events::{Message, ToolCall, ToolResult, UserMessage};
use fl_ports::testing::{FakeTool, tool_context};
use fl_ports::{
    EventSink, PreparedCall, ReshapeTool, SubagentChildRequest, SubagentChildRunner, SubagentHost,
    SubagentInvocation, SubagentRunOptions, SubagentStart, SubagentTask, Tool, ToolContext,
    ToolLimits, ToolLoading, ToolRegistry,
};
use serde_json::{Value, json};
use tokio::sync::Semaphore;

pub fn spec(id: &str) -> SubagentSpec {
    SubagentSpec {
        id: id.to_owned(),
        name: "Scout".to_owned(),
        description: "Read-only recon".to_owned(),
        system_prompt: "You are Scout.".to_owned(),
        allowed_tools: Vec::new(),
        provider: None,
        model: None,
        permissions: Vec::new(),
        budget: SubagentBudget::default(),
        result_schema: json!({
            "type": "object",
            "properties": {"summary": {"type": "string"}},
            "required": ["summary"],
            "additionalProperties": false,
        }),
        ignores_unknown_fields: false,
        isolated: false,
        source: None,
        source_path: None,
    }
}

pub fn answer(text: &str) -> SubagentChildResult {
    SubagentChildResult {
        text: text.to_owned(),
        usage: SubagentUsage {
            input: 2.0,
            output: 3.0,
            ..SubagentUsage::default()
        },
        ..SubagentChildResult::default()
    }
}

/// A child runner from an async closure.
pub fn child<F, W>(work: F) -> SubagentChildRunner
where
    F: Fn(SubagentChildRequest) -> W + Send + Sync + 'static,
    W: Future<Output = Result<SubagentChildResult>> + Send + 'static,
{
    Arc::new(move |request| Box::pin(work(request)))
}

/// An answer of `spec`.
pub const FOUND: &str = r#"{"summary":"found it"}"#;

/// Options of a run that ends with `result`.
pub fn options(result: SubagentChildResult) -> SubagentRunOptions {
    SubagentRunOptions {
        run_child: child(move |_| {
            let result = result.clone();
            async move { Ok(result) }
        }),
        signal: None,
        parent_context: None,
        chat: None,
        session_id: None,
        on_event: None,
    }
}

pub fn runtime(run_child: SubagentChildRunner) -> SubagentRuntime {
    create_subagent_runtime(CreateSubagentRuntimeOptions {
        specs: Some(vec![spec("scout")]),
        definitions: Vec::new(),
        directories: Vec::new(),
        run_child,
        tools: None,
    })
    .expect("a runtime")
}

pub fn context() -> ToolContext {
    tool_context(Path::new("/work"))
}

/// A tool call that went well.
pub fn tool(name: &str, args: Value, output: &str) -> EventKind {
    EventKind::ToolFinished {
        call: ToolCall {
            id: "1".into(),
            name: name.into(),
            args,
            extra_content: None,
        },
        result: Box::new(ToolResult::ok(output.to_owned())),
    }
}

/// A message the person sent.
pub fn asked(content: &str) -> Message {
    let message = UserMessage {
        content: content.into(),
        sent_at: Some(1),
        ..UserMessage::default()
    };
    Message::User(Box::new(message))
}

/// Keeps every event it gets.
#[derive(Clone, Default)]
pub struct Events(Arc<Mutex<Vec<EventKind>>>);

impl Events {
    pub fn sink(&self) -> EventSink {
        let events = self.0.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    }

    pub fn all(&self) -> Vec<EventKind> {
        self.0.lock().unwrap().clone()
    }
}

/// A chat whose subagents end when `release` is called or when they are stopped.
pub struct Fixture {
    pub tasks: SubagentTasks,
    pub events: Events,
    pub requests: Arc<Mutex<Vec<SubagentChildRequest>>>,
    invocation: SubagentInvocation,
    gate: Arc<Semaphore>,
}

impl Fixture {
    pub fn new() -> Self {
        let events = Events::default();
        let requests: Arc<Mutex<Vec<SubagentChildRequest>>> = Arc::default();
        let gate = Arc::new(Semaphore::new(0));
        let (seen, open) = (requests.clone(), gate.clone());
        let run_child = child(move |request| {
            let (signal, open) = (request.signal.clone(), open.clone());
            seen.lock().unwrap().push(request);
            async move {
                tokio::select! {
                    pass = open.acquire() => pass.expect("an open gate").forget(),
                    _ = signal.cancelled() => {}
                }
                Ok(answer(r#"{"summary":"done"}"#))
            }
        });
        let invocation = (runtime(run_child).factory)(&context());
        Self {
            tasks: SubagentTasks::new(events.sink()),
            events,
            requests,
            invocation,
            gate,
        }
    }

    pub fn start(&self, prompt: &str) -> SubagentTask {
        self.start_with(prompt, None)
    }

    pub fn start_with(&self, prompt: &str, allow_peers: Option<bool>) -> SubagentTask {
        let start = SubagentStart {
            agent: "scout".to_owned(),
            prompt: prompt.to_owned(),
            allow_peers,
            ..SubagentStart::default()
        };
        self.tasks
            .start(start, self.invocation.clone(), "chat", "call_1")
    }

    /// Lets the subagent that started first end.
    pub fn release(&self) {
        self.gate.add_permits(1);
    }

    /// Waits until this many subagents run.
    pub async fn running(&self, count: usize) {
        while self.requests.lock().unwrap().len() < count {
            tokio::task::yield_now().await;
        }
    }
}

/// Tools by name; only what subagents ask of a registry works.
pub struct Tools(pub Vec<&'static str>);

impl ToolRegistry for Tools {
    fn list(&self) -> Vec<Arc<dyn Tool>> {
        let tools = self
            .0
            .iter()
            .map(|name| Arc::new(FakeTool::new(name, "")) as Arc<dyn Tool>);
        tools.collect()
    }

    fn authorize(&self, name: &str, context: &ToolContext) -> Option<String> {
        (!self.0.contains(&name)).then(|| format!("{name} is off in {}", context.session_id))
    }

    fn specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }

    fn get(&self, _name: &str) -> Option<Arc<dyn Tool>> {
        None
    }

    fn for_session(self: Arc<Self>, _: &[Message]) -> Arc<dyn ToolRegistry> {
        self
    }

    fn for_model(self: Arc<Self>, _: ToolLoading) -> Arc<dyn ToolRegistry> {
        self
    }

    fn keep_texts(self: Arc<Self>, _: &BTreeMap<String, String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn hide_specs(self: Arc<Self>, _: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn reshape(self: Arc<Self>, _: ReshapeTool<'_>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn without(self: Arc<Self>, _: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn set_limits(&self, _: ToolLimits) {}

    fn waits(&self, _: &str) -> bool {
        false
    }

    fn unloaded(&self, _: &str) -> bool {
        false
    }

    fn loaded_tools(&self) -> Vec<String> {
        Vec::new()
    }

    fn load(&self, _: &[String]) {}

    fn load_refused(&self, _: &ToolResult) {}

    fn canonical_name(&self, name: &str) -> String {
        name.to_owned()
    }

    fn static_specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }

    fn waiting_specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }

    fn prepare(&self, _: &ToolCall) -> Result<PreparedCall, Box<ToolResult>> {
        Err(Box::default())
    }

    fn run(&self, _: PreparedCall, _: ToolContext) -> BoxFuture<'static, ToolResult> {
        Box::pin(async { ToolResult::default() })
    }
}
