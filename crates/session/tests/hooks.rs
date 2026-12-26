//! Hooks around a run.

use std::sync::{Arc, Mutex};

use fl_events::RunStopReason;
use fl_events::hooks::{HookInput, HookName, HookOutcome};

use crate::support::{Chat, Hooks, Model, lock};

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
