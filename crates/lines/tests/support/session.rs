//! A chat session that asks the model and runs its calls, and nothing more.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Error, Result, time};
use fl_events::command::RunCommand;
use fl_events::event::{ErrorEvent, MessageFinished, SessionStarted};
use fl_events::message::{AssistantMessage, ToolMessage, UserMessage};
use fl_events::message_time::MessageTime;
use fl_events::provider::{ModelEvent, ModelRequest, ToolSchema};
use fl_events::run_result::RunStopReason;
use fl_events::tool::ToolCall;
use fl_events::{Command, Event, EventKind, Message, RunResult, ToolResult, Usage};
use fl_ports::testing::tool_context;
use fl_ports::{
    CommandReply, EventListener, PreparedCall, ReshapeTool, SessionHandle, SessionOpener,
    SessionOptions, SessionPeek, SessionUpdate, Subscription, TimedEvent, Tool, ToolContext,
    ToolLimits, ToolLoading, ToolRegistry,
};
use futures_util::StreamExt;
use serde_json::json;

use super::lock;

struct Tools(Vec<Arc<dyn Tool>>);

/// Runs calls as they come: it repairs and checks nothing.
pub fn registry(tools: Vec<Arc<dyn Tool>>) -> Arc<dyn ToolRegistry> {
    Arc::new(Tools(tools))
}

fn failed(error: String) -> ToolResult {
    ToolResult {
        error: Some(error),
        ..ToolResult::default()
    }
}

impl ToolRegistry for Tools {
    fn list(&self) -> Vec<Arc<dyn Tool>> {
        self.0.clone()
    }

    fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.0.iter().find(|tool| tool.spec().name == name).cloned()
    }

    fn specs(&self) -> Vec<ToolSchema> {
        self.0.iter().map(|tool| tool.spec().schema()).collect()
    }

    fn prepare(&self, call: &ToolCall) -> Result<PreparedCall, Box<ToolResult>> {
        let unknown = || Box::new(failed(format!("Unknown tool {}", call.name)));
        let tool = self.get(&call.name).ok_or_else(unknown)?;
        let args = tool.refine(call.args.clone()).map_err(|issues| {
            let issues: Vec<_> = issues.into_iter().map(|issue| issue.message).collect();
            Box::new(failed(issues.join("; ")))
        })?;
        let call = ToolCall {
            args,
            ..call.clone()
        };
        Ok(PreparedCall {
            call,
            tool,
            repaired: false,
        })
    }

    fn run(&self, call: PreparedCall, context: ToolContext) -> BoxFuture<'static, ToolResult> {
        let done = call.tool.execute(call.call.args, context);
        Box::pin(async move { done.await.unwrap_or_else(|error| failed(error.message)) })
    }

    fn authorize(&self, _: &str, _: &ToolContext) -> Option<String> {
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
        self.specs()
    }

    fn waiting_specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }
}

pub struct Opener;

impl SessionOpener for Opener {
    fn open(
        &self,
        options: SessionOptions,
        _events: Vec<TimedEvent>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>> {
        let id = options.session_id.clone().unwrap_or_default();
        let chat: Arc<dyn SessionHandle> = Arc::new(Chat(Arc::new(Inner {
            id,
            options: Mutex::new(options),
            history: Mutex::default(),
            listeners: Mutex::default(),
            running: AtomicBool::new(false),
            stop: Mutex::new(Abort::new()),
        })));
        Box::pin(async move { Ok(chat) })
    }
}

struct Inner {
    id: String,
    options: Mutex<SessionOptions>,
    history: Mutex<Vec<Message>>,
    listeners: Mutex<Vec<EventListener>>,
    running: AtomicBool,
    stop: Mutex<Abort>,
}

struct Chat(Arc<Inner>);

impl Inner {
    fn emit(&self, kind: impl Into<EventKind>) {
        let event = Event::new(&self.id, kind.into());
        let listeners = lock(&self.listeners).clone();
        for listener in listeners {
            listener(&event);
        }
    }

    /// Asks the model once; `true` when the turn goes on.
    async fn step(&self, options: &SessionOptions, signal: &Abort) -> Result<bool> {
        if let Some(take) = &options.take_notices {
            for note in take().await {
                lock(&self.history).push(Message::user(note.text));
            }
        }
        let request = ModelRequest {
            model: options.model.clone(),
            system: options.system.to_string(),
            messages: Arc::new(lock(&self.history).clone()),
            tools: Arc::new(options.tools.specs()),
            max_tokens: options.max_output_tokens,
            reasoning: options.reasoning,
            variant: options.variant.clone(),
            prompt_cache_key: Some(self.id.clone()),
            ..ModelRequest::default()
        };
        let mut stream = options.provider.stream(request, signal.clone(), None);
        let mut answer = AssistantMessage::default();
        while let Some(event) = stream.next().await {
            match event? {
                ModelEvent::Text { delta } => answer.content.push_str(&delta),
                ModelEvent::ToolCall { id, name, args, .. } => {
                    answer.tool_calls.push(ToolCall {
                        id,
                        name,
                        args,
                        extra_content: None,
                    });
                }
                _ => {}
            }
        }
        let calls = answer.tool_calls.clone();
        self.emit(EventKind::MessageFinished(Box::new(MessageFinished {
            text: answer.content.clone(),
            tool_calls: calls.clone(),
            ..MessageFinished::default()
        })));
        lock(&self.history).push(Message::Assistant(answer));
        let mut goes_on = !calls.is_empty();
        for call in calls {
            let mut context = tool_context(&options.cwd);
            context.call_id = Some(call.id.as_str().into());
            context.signal = signal.clone();
            let result = match options.tools.prepare(&call) {
                Ok(prepared) => options.tools.run(prepared, context).await,
                Err(refused) => *refused,
            };
            goes_on &= result.terminate != Some(true);
            let error = result.error.clone().filter(|_| !result.ok);
            lock(&self.history).push(Message::Tool(ToolMessage {
                tool_call_id: call.id.clone(),
                name: call.name.clone(),
                content: error.unwrap_or_else(|| result.output.clone()),
                ..ToolMessage::default()
            }));
            let result = Box::new(result);
            self.emit(EventKind::ToolFinished { call, result });
        }
        Ok(goes_on)
    }

    /// `queue_id` marks a run that the chat started by itself from its queue.
    async fn run(&self, run: RunCommand, queue_id: Option<String>) -> RunResult {
        let signal = Abort::new();
        *lock(&self.stop) = signal.clone();
        self.running.store(true, Ordering::SeqCst);
        let options = lock(&self.options).clone();
        let sent_at = time::now_ms();
        lock(&self.history).push(
            UserMessage {
                content: run.prompt.clone(),
                sent_at: Some(sent_at),
                ..UserMessage::default()
            }
            .into(),
        );
        self.emit(EventKind::SessionStarted(Box::new(SessionStarted {
            queue_id,
            prompt: run.prompt,
            time: Some(MessageTime {
                sent_at,
                note: String::new(),
            }),
            ..SessionStarted::default()
        })));
        let mut stop_reason = RunStopReason::End;
        loop {
            match self.step(&options, &signal).await {
                Ok(true) => {}
                Ok(false) => break,
                Err(error) => {
                    self.emit(ErrorEvent {
                        code: "provider_failed".to_owned(),
                        message: error.message,
                        ..ErrorEvent::default()
                    });
                    stop_reason = RunStopReason::Error;
                    break;
                }
            }
        }
        self.running.store(false, Ordering::SeqCst);
        let result = RunResult {
            session_id: self.id.clone(),
            pass: true,
            stop_reason,
            summary: String::new(),
            turns: 1,
            usage: Usage::default(),
            budget: None,
        };
        self.emit(EventKind::SessionFinished {
            result: Box::new(result.clone()),
        });
        result
    }
}

impl SessionHandle for Chat {
    fn send(&self, command: Command) -> BoxFuture<'static, Result<CommandReply>> {
        let inner = self.0.clone();
        Box::pin(async move {
            match command {
                Command::Run(run) => {
                    let result = inner.run(*run, None).await;
                    return Ok(CommandReply::Run(Box::new(result)));
                }
                Command::Stop { .. } => lock(&inner.stop).cancel(),
                Command::QueueAdd(message) if inner.running.load(Ordering::SeqCst) => {
                    lock(&inner.history).push(Message::user(message.text));
                }
                // An idle chat starts a run from its queue by itself.
                Command::QueueAdd(message) => {
                    let id = message.id;
                    let run = RunCommand {
                        prompt: message.text,
                        ..RunCommand::default()
                    };
                    tokio::spawn(async move { inner.run(run, id).await });
                }
                _ => return Err(Error::invalid("Not in this chat.")),
            }
            Ok(CommandReply::Json(json!({ "ok": true })))
        })
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        lock(&self.0.listeners).push(listener);
        let inner = self.0.clone();
        Subscription::new(Box::new(move || lock(&inner.listeners).clear()))
    }

    fn update(&self, change: SessionUpdate) {
        change(&mut lock(&self.0.options));
    }

    fn is_busy(&self) -> bool {
        self.0.running.load(Ordering::SeqCst)
    }

    fn is_running(&self) -> bool {
        self.is_busy()
    }

    fn peek(&self) -> SessionPeek {
        SessionPeek::default()
    }

    fn waits_for(&self, _: &str) -> bool {
        false
    }

    fn session_id(&self) -> Option<String> {
        Some(self.0.id.clone())
    }

    fn history(&self) -> Vec<Message> {
        lock(&self.0.history).clone()
    }

    fn append_history(&self, messages: Vec<Message>) {
        lock(&self.0.history).extend(messages);
    }

    fn flush(&self) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn settled(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}
