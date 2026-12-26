use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_agent_context::{ChatHistory, CompactionOptions, CompactionRequest};
use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::event::ContextCompacted;
use fl_events::provider::ToolSchema;
use fl_events::{
    AssistantMessage, EventKind, Message, ToolCall, ToolMessage, ToolResult, UserMessage,
};
use fl_memory::{PageWriter, PageWriterOptions};
use fl_ports::testing::{ScriptedProvider, tool_context};
use fl_ports::{
    ContextLimits, PreparedCall, ReshapeTool, RunLanguage, Tool, ToolContext, ToolLimits,
    ToolLoading, ToolRegistry,
};
use fl_proto::compaction::{CompactionProgress, CompactionReason};
use serde_json::{Value, json};

/// A registry that only describes its tools.
#[derive(Default)]
pub struct Specs(pub Vec<ToolSchema>);

impl ToolRegistry for Specs {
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
    fn get(&self, _: &str) -> Option<Arc<dyn Tool>> {
        None
    }
    fn list(&self) -> Vec<Arc<dyn Tool>> {
        Vec::new()
    }
    fn canonical_name(&self, name: &str) -> String {
        name.to_owned()
    }
    fn authorize(&self, _: &str, _: &ToolContext) -> Option<String> {
        None
    }
    fn specs(&self) -> Vec<ToolSchema> {
        self.0.clone()
    }
    fn static_specs(&self) -> Vec<ToolSchema> {
        self.0.clone()
    }
    fn waiting_specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }
    fn prepare(&self, _: &ToolCall) -> Result<PreparedCall, Box<ToolResult>> {
        Err(Box::new(ToolResult::default()))
    }
    fn run(&self, _: PreparedCall, _: ToolContext) -> BoxFuture<'static, ToolResult> {
        Box::pin(async { ToolResult::default() })
    }
}

/// Marks what went through it.
pub struct Marking {
    pub broken: bool,
}

impl RunLanguage for Marking {
    fn language(&self) -> String {
        "ru".to_owned()
    }
    fn input<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { Ok(format!("en({text})")) })
    }
    fn output<'a>(&'a self, text: &'a str, _: Abort) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { Ok(text.to_owned()) })
    }
    fn display<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            match self.broken {
                true => Err(Error::cancelled()),
                false => Ok(format!("ru({})", text.len())),
            }
        })
    }
    fn remember(&self, _: &str, _: &str) {}
}

pub struct Bench {
    pub history: ChatHistory,
    pub provider: Arc<ScriptedProvider>,
    pub options: CompactionOptions,
    events: Arc<Mutex<Vec<EventKind>>>,
}

/// A chat with a window of `window` tokens, 2,000 of them for the answer.
pub fn bench(folder: &Path, window: u64, messages: Vec<Message>) -> Bench {
    let events: Arc<Mutex<Vec<EventKind>>> = Arc::default();
    let sink = events.clone();
    let provider = ScriptedProvider::new(Vec::new());
    let mut context = tool_context(folder);
    context.log_dir = folder.join("logs").into();
    Bench {
        history: ChatHistory::new(messages),
        provider: provider.clone(),
        options: CompactionOptions::new(
            provider,
            Arc::new(Specs::default()),
            "You are the agent.",
            ContextLimits {
                window,
                reserve: 2_000,
                working_set_tokens: None,
            },
            4_000,
            Arc::new(move |event| sink.lock().unwrap().push(event)),
            context,
        ),
        events,
    }
}

impl Bench {
    pub fn events(&self) -> Vec<EventKind> {
        self.events.lock().unwrap().clone()
    }

    /// Lets the next compaction find this request.
    pub fn request(&mut self, request: CompactionRequest) {
        let waiting = Mutex::new(Some(request));
        self.options.take_request = Some(Arc::new(move || waiting.lock().unwrap().take()));
    }

    pub fn text(&self, at: usize) -> String {
        self.history.messages()[at].content().to_owned()
    }

    /// Reasons of compactions that ended without a summary.
    pub fn ends(&self) -> Vec<CompactionReason> {
        let reason = |event| match event {
            EventKind::ContextCompaction(CompactionProgress { reason, .. }) => reason,
            _ => None,
        };
        self.events().into_iter().filter_map(reason).collect()
    }
}

pub fn person(text: &str) -> Message {
    UserMessage {
        content: text.to_owned(),
        ..UserMessage::default()
    }
    .into()
}

pub fn answer(text: &str, calls: &[(&str, &str, Value)]) -> Message {
    let call = |(id, name, args): &(&str, &str, Value)| ToolCall {
        id: (*id).to_owned(),
        name: (*name).to_owned(),
        args: args.clone(),
        extra_content: None,
    };
    AssistantMessage {
        content: text.to_owned(),
        tool_calls: calls.iter().map(call).collect(),
        ..AssistantMessage::default()
    }
    .into()
}

pub fn output(id: &str, name: &str, text: &str) -> Message {
    ToolMessage {
        tool_call_id: id.to_owned(),
        name: name.to_owned(),
        content: text.to_owned(),
        ..ToolMessage::default()
    }
    .into()
}

/// Different text of about `tokens` tokens.
pub fn prose(tokens: usize) -> String {
    (0..tokens / 4)
        .map(|n| format!("line {n:06} abc\n"))
        .collect()
}

/// A question, then `turns` calls with an output of `tokens` each.
pub fn long_page(turns: usize, tokens: usize) -> Vec<Message> {
    let mut messages = vec![person("Fix the parser.")];
    for turn in 0..turns {
        let id = format!("c{turn}");
        let args = JsonObject::from_iter([("path".to_owned(), Value::from(format!("f{turn}.rs")))]);
        messages.push(answer(
            &format!("Reading {turn}."),
            &[(&id, "read", Value::Object(args))],
        ));
        messages.push(output(&id, "read", &prose(tokens)));
    }
    messages
}

/// A summary as the model writes it.
pub fn page(progress: &str) -> String {
    json!({
        "progress": progress,
        "locations": "parser.rs",
        "instructions": "Keep the tests.",
        "nextSteps": "Write the fix.",
        "risks": "None."
    })
    .to_string()
}

/// A finished page and a new request.
pub fn pages() -> Vec<Message> {
    let mut messages = long_page(3, 2_000);
    messages.push(answer("Fixed.", &[]));
    messages.push(
        UserMessage {
            sent_at: Some(1_700_000_000_000),
            ..person("Now the lexer.").as_user().unwrap().clone()
        }
        .into(),
    );
    messages.push(answer("Looking.", &[]));
    messages
}

/// The first compaction that was announced as done.
pub fn compacted(chat: &Bench) -> ContextCompacted {
    let found = chat.events().into_iter().find_map(|event| match event {
        EventKind::ContextCompacted(event) => Some(*event),
        _ => None,
    });
    found.expect("a compaction")
}

/// Gives the chat a page writer and one tool.
pub fn with_writer(chat: &mut Bench) {
    let options = PageWriterOptions {
        provider: chat.options.provider.clone(),
        max_output_tokens: 4_000,
        context_window: chat.options.limits.window,
        reasoning: None,
        sink: None,
        memory_checkpoint: None,
        on_event: Some(chat.options.emit.clone()),
    };
    chat.options.page_writer = Some(Arc::new(PageWriter::new(options, 0)));
    let read = json!({
        "name": "read", "description": "Reads a file.", "parameters": {"type": "object"}
    });
    chat.options.tools = Arc::new(Specs(vec![serde_json::from_value(read).unwrap()]));
}
