//! Hooks around a run.

use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture};
use fl_events::RunStopReason;
use fl_events::command::StopMode;
use fl_events::hooks::{HookInput, HookName, HookOutcome};
use fl_ports::HookRunner;
use fl_ports::testing::FakeTool;
use serde_json::json;

use crate::support::{Chat, Gate, Hooks, Model, call, ended, lock};

fn chat(
    model: &Arc<Model>,
    answer: impl Fn(HookName, &HookInput) -> HookOutcome + Send + Sync + 'static,
) -> (Chat, Arc<Hooks>) {
    let hooks = Arc::new(Hooks {
        answer: Box::new(answer),
        asked: Mutex::default(),
    });
    let runner = hooks.clone();
    let chat = Chat::with(model, Vec::new(), |options, parts| {
        options.hooks = [(HookName::UserPromptSubmit, Vec::new())].into();
        parts.hooks = Arc::new(move |_, _| runner.clone());
    });
    (chat, hooks)
}

#[tokio::test]
async fn hooks_add_context_and_hear_the_end() {
    let model = Model::plain();
    let (chat, hooks) = chat(&model, |name, input| HookOutcome {
        context: match name {
            HookName::UserPromptSubmit => {
                vec![format!("hook saw {}", input.prompt.clone().unwrap())]
            }
            _ => Vec::new(),
        },
        ..HookOutcome::default()
    });
    chat.run("hello").await;
    let first = &model.last_messages()[0];
    assert!(
        first.contains("hook saw hello") && first.ends_with("hello"),
        "{first}"
    );
    let asked = lock(&hooks.asked);
    let names: Vec<_> = asked.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        [
            HookName::SessionStart,
            HookName::UserPromptSubmit,
            HookName::Stop,
            HookName::SessionEnd
        ]
    );
    assert_eq!(asked[3].1.stop_reason.as_deref(), Some("end"));
}

#[tokio::test]
async fn a_hook_can_refuse_a_message() {
    let model = Model::plain();
    let (chat, _) = chat(&model, |name, _| HookOutcome {
        blocked: name == HookName::UserPromptSubmit,
        ..HookOutcome::default()
    });
    let result = chat.run("hello").await;
    assert_eq!(result.stop_reason, RunStopReason::Error);
    let expected = "Prompt blocked by hook: userPromptSubmit denied the operation";
    assert_eq!(result.summary, expected);
    assert!(model.requests().is_empty());
}

#[tokio::test]
async fn a_run_cut_at_its_turn_limit_fires_no_stop_hook() {
    let model = Model::new(|_, _, _| Box::pin(async { Ok(call("c1", "work", json!({}))) }));
    let hooks = Arc::new(Hooks {
        answer: Box::new(|_, _| HookOutcome::default()),
        asked: Mutex::default(),
    });
    let runner = hooks.clone();
    let work = vec![Arc::new(FakeTool::new("work", "done")) as _];
    let chat = Chat::with(&model, work, |options, parts| {
        options.hooks = [(HookName::Stop, Vec::new())].into();
        options.run_loop.max_turns = 1;
        parts.hooks = Arc::new(move |_, _| runner.clone());
    });
    assert_eq!(chat.run("hello").await.stop_reason, RunStopReason::MaxTurns);
    let asked = lock(&hooks.asked);
    assert!(asked.iter().all(|(name, _)| *name != HookName::Stop));
}

/// Its `sessionEnd` hook goes on until it is cancelled.
struct Hanging(Gate);

impl HookRunner for Hanging {
    fn has(&self, _: HookName) -> bool {
        true
    }

    fn run(&self, event: HookName, _: HookInput, signal: Abort) -> BoxFuture<'static, HookOutcome> {
        let started = self.0.clone();
        Box::pin(async move {
            if event == HookName::SessionEnd {
                started.cancel();
                signal.cancelled().await;
            }
            HookOutcome::default()
        })
    }
}

#[tokio::test]
async fn a_stop_ends_the_hooks_of_the_end() {
    let started = Gate::new();
    let runner = Arc::new(Hanging(started.clone()));
    let model = Model::plain();
    let chat = Chat::with(&model, Vec::new(), |options, parts| {
        options.hooks = [(HookName::SessionEnd, Vec::new())].into();
        parts.hooks = Arc::new(move |_, _| runner.clone());
    });
    let running = chat.start("hello");
    started.cancelled().await;
    chat.stop(StopMode::Force).await;
    assert_eq!(ended(running.await).stop_reason, RunStopReason::End);
}
