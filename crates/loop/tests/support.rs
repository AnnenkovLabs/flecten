//! A chat with a scripted model, fake tools and a record of its events.

use std::sync::{Arc, Mutex};

use fl_agent_context::{ChatHistory, CompactionOptions, LoopOptions};
use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Error, Result};
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::{EventKind, Message, ToolResult, Usage};
use fl_loop::{LoopParts, LoopRun, OpenModelStream, run_agent};
use fl_ports::testing::{FakeTool, ScriptedProvider, Turn, tool_context};
use fl_ports::{ContextLimits, LoopResult, ModelProvider};
use fl_prompt::goal::{GoalInit, GoalState};
use serde_json::{Value, json};

use crate::registry::Registry;

pub struct Chat {
    pub folder: TempDir,
    pub provider: Arc<ScriptedProvider>,
    pub events: Arc<Mutex<Vec<EventKind>>>,
    pub run: LoopRun,
}

pub fn direct_stream() -> OpenModelStream {
    Arc::new(
        |provider: Arc<dyn ModelProvider>, request, signal, _, on_rate_limit| {
            provider.stream(request, signal, on_rate_limit)
        },
    )
}

pub fn chat(turns: Vec<Turn>, tools: Vec<FakeTool>) -> Chat {
    let folder = temp_dir();
    let provider = ScriptedProvider::new(turns);
    let events = Arc::<Mutex<Vec<EventKind>>>::default();
    let log = events.clone();
    let limits = ContextLimits {
        window: 100_000,
        reserve: 1000,
        working_set_tokens: None,
    };
    let base = CompactionOptions::new(
        provider.clone(),
        Arc::new(Registry::new(tools)),
        "test",
        limits,
        1000,
        Arc::new(move |event| log.lock().unwrap().push(event)),
        tool_context(&folder),
    );
    let mut options = LoopOptions::new(base, ChatHistory::default());
    options.max_turns = 8;
    options.parallel_tools = true;
    let run = LoopRun {
        prompt: "original request".to_owned(),
        options,
        goal: None,
        retry: None,
        parts: LoopParts {
            model_stream: direct_stream(),
            nested: Arc::new(|tools, _, authorize| Arc::new(Registry::of(tools, Some(authorize)))),
        },
    };
    Chat {
        folder,
        provider,
        events,
        run,
    }
}

impl Chat {
    pub async fn go(&self) -> Result<LoopResult> {
        run_agent(self.run.clone()).await
    }

    pub fn events(&self) -> Vec<EventKind> {
        self.events.lock().unwrap().clone()
    }

    /// Why each turn ended.
    pub fn reasons(&self) -> Vec<String> {
        let events = self.events().into_iter();
        events
            .filter_map(|event| match event {
                EventKind::TurnFinished { reason, .. } => Some(reason),
                _ => None,
            })
            .collect()
    }

    pub fn with_goal(&mut self, criteria: &[&str]) -> Arc<Mutex<GoalState>> {
        let goal = GoalInit {
            criteria: criteria.iter().map(|text| (*text).to_owned()).collect(),
            ..GoalInit::new("goal", "Fix and check")
        };
        let goal = Arc::new(Mutex::new(GoalState::new(goal).unwrap()));
        self.run.goal = Some(goal.clone());
        goal
    }
}

pub fn text(delta: &str) -> Result<ModelEvent> {
    Ok(ModelEvent::Text {
        delta: delta.to_owned(),
    })
}

pub fn reasoning(delta: &str) -> Result<ModelEvent> {
    Ok(ModelEvent::Reasoning {
        delta: delta.to_owned(),
    })
}

pub fn call(id: &str, name: &str, args: Value) -> Result<ModelEvent> {
    Ok(ModelEvent::ToolCall {
        id: id.to_owned(),
        name: name.to_owned(),
        args,
        extra_content: None,
    })
}

pub fn receipt(input: u64, output: u64) -> Result<ModelEvent> {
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

pub fn done(reason: StopReason) -> Result<ModelEvent> {
    Ok(ModelEvent::Done {
        reason,
        response: None,
    })
}

pub fn says(answer: &str) -> Turn {
    vec![text(answer), done(StopReason::End)]
}

pub fn calls(calls: Vec<Result<ModelEvent>>) -> Turn {
    calls
        .into_iter()
        .chain([done(StopReason::ToolUse)])
        .collect()
}

/// Calls of an answer that the output limit cut.
pub fn cut(calls: Vec<Result<ModelEvent>>) -> Turn {
    calls
        .into_iter()
        .chain([done(StopReason::MaxTokens)])
        .collect()
}

pub fn breaks(error: Error) -> Turn {
    vec![Err(error)]
}

/// A tool whose results carry `data`.
pub fn answering(name: &str, output: &str, data: Value) -> FakeTool {
    let result = ToolResult {
        data: Some(data),
        ..ToolResult::ok(output.to_owned())
    };
    FakeTool {
        answer: Arc::new(move |_, _| {
            let result = result.clone();
            Box::pin(async move { Ok(result) })
        }),
        ..FakeTool::new(name, "")
    }
}

/// `write` that changes the file its call names.
pub fn writing() -> FakeTool {
    let mut tool = FakeTool::new("write", "");
    tool.spec.mutating = true;
    tool.answer = Arc::new(|args, context| {
        Box::pin(async move {
            let path = args["path"].as_str().unwrap();
            std::fs::write(context.cwd.join(path), args["content"].as_str().unwrap()).unwrap();
            Ok(ToolResult {
                data: Some(json!({ "path": path })),
                ..ToolResult::ok("written".to_owned())
            })
        })
    });
    tool
}

pub fn roles(messages: &[Message]) -> Vec<&'static str> {
    let role = |message: &Message| match message {
        Message::User(_) => "user",
        Message::Assistant(_) => "assistant",
        Message::Tool(_) => "tool",
    };
    messages.iter().map(role).collect()
}

/// Ids of the calls that have a result.
pub fn answered(messages: &[Message]) -> Vec<&str> {
    let results = messages.iter().filter_map(Message::as_tool);
    results.map(|result| result.tool_call_id.as_str()).collect()
}
