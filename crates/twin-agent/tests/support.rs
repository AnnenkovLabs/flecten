//! A project folder with a profile of its own and a model that answers as a test says.

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_agent_services::SessionModelOptions;
use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, Result};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_events::{Message, Usage, UsagePrice};
use fl_ports::testing::{Turn, tool_limits};
use fl_ports::{ContextLimits, LoopLimits, ModelProvider, ModelStream, OnRateLimit};
use fl_proto_services::twin::{TwinSnapshot, TwinTrainingState};
use fl_twin_agent::{ProjectTwin, TwinAccess, TwinOptions, TwinTarget, TwinToolSet};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

mod parts;

use parts::parts;

type Answer = Box<dyn FnMut(&ModelRequest) -> Turn + Send>;

/// A model that answers with a function. Behind a gate it reports its usage and then waits.
pub struct Model {
    name: String,
    answer: Mutex<Answer>,
    requests: Mutex<Vec<ModelRequest>>,
    gate: Option<Semaphore>,
}

impl Model {
    pub fn new(
        name: &str,
        answer: impl FnMut(&ModelRequest) -> Turn + Send + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            name: name.to_owned(),
            answer: Mutex::new(Box::new(answer)),
            requests: Mutex::default(),
            gate: None,
        })
    }

    pub fn gated(answer: impl FnMut(&ModelRequest) -> Turn + Send + 'static) -> Arc<Self> {
        let mut model = Arc::into_inner(Self::new("test", answer)).unwrap();
        model.gate = Some(Semaphore::new(0));
        Arc::new(model)
    }

    /// Lets this many requests through.
    pub fn open(&self, requests: usize) {
        self.gate.as_ref().unwrap().add_permits(requests);
    }

    pub fn requests(&self) -> Vec<ModelRequest> {
        self.requests.lock().unwrap().clone()
    }

    pub fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    /// Waits until this many requests have arrived.
    pub async fn reached(&self, requests: usize) {
        eventually(|| self.count() >= requests).await;
    }

    pub fn target(self: &Arc<Self>) -> TwinTarget {
        let price: UsagePrice = Arc::new(|_| Some(0.01));
        TwinTarget {
            model: SessionModelOptions {
                provider: Arc::new(Shared(self.clone())),
                provider_id: "test".to_owned(),
                model: self.name.clone(),
                max_output_tokens: 8192,
                reasoning: None,
                variant: None,
                context: ContextLimits {
                    window: 128_000,
                    reserve: 8192,
                    working_set_tokens: None,
                },
                price,
                price_for: Arc::new(|_, _| None),
                audio_types: None,
                modalities: Some(Arc::new(vec!["text".to_owned(), "image".to_owned()])),
                vision: None,
            },
            limits: tool_limits(),
            run_loop: LoopLimits {
                max_turns: 20,
                continuations: 2,
                parallel_tools: true,
                step_reflection: false,
                reasoning_sandwich: false,
            },
            terminal: None,
        }
    }
}

struct Shared(Arc<Model>);

impl ModelProvider for Shared {
    fn id(&self) -> &str {
        "test"
    }

    fn model(&self) -> &str {
        &self.0.name
    }

    fn stream(&self, request: ModelRequest, signal: Abort, _: Option<OnRateLimit>) -> ModelStream {
        let model = self.0.clone();
        let events = (model.answer.lock().unwrap())(&request);
        model.requests.lock().unwrap().push(request);
        let has_gate = model.gate.is_some();
        let wait = async move {
            if let Some(gate) = &model.gate {
                tokio::select! {
                    permit = gate.acquire() => permit.unwrap().forget(),
                    _ = signal.cancelled() => return signal.check().err().map(Err),
                }
            }
            None
        };
        let gate = futures_util::stream::once(wait).filter_map(std::future::ready);
        let mut events = events.into_iter();
        let first: Turn = events.by_ref().take(usize::from(has_gate)).collect();
        futures_util::stream::iter(first)
            .chain(gate)
            .chain(futures_util::stream::iter(events))
            .boxed()
    }
}

pub async fn eventually(mut is_true: impl FnMut() -> bool) {
    for _ in 0..2000 {
        if is_true() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("It never happened.");
}

pub fn usage(input: u64, output: u64) -> Result<ModelEvent> {
    Ok(ModelEvent::Usage {
        provider: None,
        model: None,
        attempt_id: None,
        usage: Usage {
            input,
            output,
            ..Usage::default()
        },
    })
}

/// Usage first, so that it is known when the rest never comes.
pub fn say(value: &Value) -> Turn {
    say_text(&value.to_string())
}

pub fn say_text(text: &str) -> Turn {
    vec![
        usage(20, 10),
        Ok(ModelEvent::Text {
            delta: text.to_owned(),
        }),
        Ok(ModelEvent::Done {
            reason: StopReason::End,
            response: None,
        }),
    ]
}

pub fn call(name: &str, args: Value) -> Turn {
    vec![
        usage(20, 10),
        Ok(ModelEvent::ToolCall {
            id: "call".to_owned(),
            name: name.to_owned(),
            args,
            extra_content: None,
        }),
        Ok(ModelEvent::Done {
            reason: StopReason::ToolUse,
            response: None,
        }),
    ]
}

pub fn decision(voice: &str) -> Turn {
    say(&json!({
        "verdict": "pass", "voice": voice, "instructions": "", "entryIds": [], "emotion": "calm",
    }))
}

/// The text of every message of a request.
pub fn sent(request: &ModelRequest) -> String {
    serde_json::to_string(&*request.messages).unwrap()
}

pub fn first_text(request: &ModelRequest) -> String {
    match &request.messages[0] {
        Message::User(message) => message.content.clone(),
        other => panic!("Expected the words of the user, got {other:?}"),
    }
}

/// The ids of the messages a learning request shows.
pub fn source_ids(request: &ModelRequest) -> Vec<String> {
    let text = first_text(request);
    let lines = text
        .lines()
        .filter_map(|line| line.strip_prefix("- Source message ID: "));
    lines.map(|id| id.trim_matches('`').to_owned()).collect()
}

/// A lesson about the first message of a request.
pub fn lesson(id: &str, quote: &str, summary: &str) -> Value {
    json!({
        "reaction": "like", "strength": 2, "voice": quote, "summary": summary,
        "content": summary, "appliesWhen": "Designing checkout",
        "evidence": [{ "sourceMessageId": id, "quote": quote }],
    })
}

pub struct Fixture {
    pub cwd: TempDir,
    pub home: TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        Self {
            cwd: temp_dir(),
            home: temp_dir(),
        }
    }

    pub fn options(&self, model: &Arc<Model>) -> TwinOptions {
        let target = model.target();
        TwinOptions {
            cwd: self.cwd.to_path_buf(),
            home: Some(self.home.to_path_buf()),
            secrets: Arc::new(Vec::new),
            target: Arc::new(move |_| Ok(target.clone())),
            fallback: Arc::new(|| None),
            validate_choice: Arc::new(|_| Ok(())),
            access: Arc::new(TwinAccess::default),
            tools: TwinToolSet {
                bash: fl_tools_shell::bash_tool(),
                read: fl_tools_fs::read_tool(false),
                media_read: fl_tools_fs::media_read_tool(),
                grep: fl_tools_fs::grep_tool(),
                glob: fl_tools_fs::glob_tool(),
            },
            parts: parts(),
        }
    }

    pub async fn twin(&self, model: &Arc<Model>) -> ProjectTwin {
        ProjectTwin::open(self.options(model)).await
    }

    /// A chat of this project in which the user wrote `prompt`.
    pub fn session(&self, name: &str, prompt: &str) {
        let folder = self.cwd.join(".flecten/sessions").join(name);
        fs::create_dir_all(&folder).unwrap();
        let events = [
            json!({ "event": { "type": "message.finished", "text": "I built five steps." } }),
            json!({ "event": { "type": "session.started", "prompt": prompt } }),
        ];
        let lines = events.map(|event| event.to_string());
        fs::write(folder.join("events.jsonl"), lines.join("\n")).unwrap();
    }
}

pub fn from_flecten() -> Value {
    json!({ "sourceIds": ["flecten"] })
}

/// Waits for the end of an import.
pub async fn settled(twin: &ProjectTwin) -> TwinSnapshot {
    for _ in 0..2000 {
        let snapshot = twin.get().await.unwrap();
        let state = snapshot.training.state;
        if !matches!(
            state,
            TwinTrainingState::Reading | TwinTrainingState::Learning
        ) {
            return snapshot;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("Twin learning never settled.");
}
