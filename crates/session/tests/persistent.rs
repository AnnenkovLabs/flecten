//! Work in Persistent, whose result somebody else looks at.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fl_delegation::subagents::{RegistryRunner, SubagentRegistry};
use fl_events::command::RunCommand;
use fl_events::event::RunRole;
use fl_events::subagent::SubagentChildResult;
use fl_events::{Command, RunStopReason};
use fl_ports::{SessionOptions, SubagentInvocation, SubagentRunnerFactory};
use fl_proto::difficulty::Difficulty;
use serde_json::json;

use crate::support::{Chat, Model, ended, said};

/// A reviewer that always finds the same gap.
fn never_content(looks: &Arc<AtomicUsize>) -> SubagentRunnerFactory {
    let looks = looks.clone();
    let kinds = Arc::new(SubagentRegistry::new(Vec::new()).expect("no kinds"));
    Arc::new(move |_| {
        let looks = looks.clone();
        SubagentInvocation {
            runner: Arc::new(RegistryRunner::new(kinds.clone())),
            run_child: Arc::new(move |_| {
                looks.fetch_add(1, Ordering::Relaxed);
                Box::pin(async {
                    let opinion = json!({ "verdict": "disagree", "reason": "No test covers it." });
                    Ok(SubagentChildResult {
                        text: opinion.to_string(),
                        ..SubagentChildResult::default()
                    })
                })
            }),
            signal: None,
        }
    })
}

#[tokio::test]
async fn in_persistent_an_objection_sends_the_work_back_into_the_same_run() {
    let model = Model::plain();
    let looks = Arc::new(AtomicUsize::new(0));
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        options.subagent_runner = Some(never_content(&looks));
    });
    let persistent = Command::Run(Box::new(RunCommand {
        prompt: "finish it".into(),
        difficulty: Some(Difficulty::Persistent),
        ..RunCommand::default()
    }));
    let result = ended(chat.session.send(persistent).await);
    assert_eq!(result.stop_reason, RunStopReason::End);
    // The author only repeated itself, so both positions reach the user and nobody looks again.
    assert_eq!(looks.load(Ordering::Relaxed), 1);
    assert!(result.summary.starts_with("reply 2"), "{}", result.summary);
    assert!(result.summary.contains("No test covers it."));
    let history: Vec<_> = chat.session.history().iter().map(said).collect();
    assert_eq!(history.len(), 4, "{history:?}");
    assert!(history[0].starts_with("finish it"), "{}", history[0]);
    assert_eq!(history[1], "reply 1");
    assert!(history[2].contains("No test covers it."), "{}", history[2]);
    assert_eq!(history[3], "reply 2");
    assert_eq!(chat.count("session.started"), 1);
    assert_eq!(chat.count("session.finished"), 1);
}

#[tokio::test]
async fn nobody_looks_at_other_modes_at_the_talker_or_at_what_twin_reviews() {
    type Change = fn(&mut SessionOptions);
    let table: [(Difficulty, Change); 3] = [
        (Difficulty::Flash, |_| {}),
        (Difficulty::Persistent, |options| {
            options.role = Some(RunRole::Talker);
        }),
        (Difficulty::Persistent, |options| {
            options.reviewed_outside = Some(Arc::new(|| Box::pin(async { true })));
        }),
    ];
    for (difficulty, change) in table {
        let looks = Arc::new(AtomicUsize::new(0));
        let chat = Chat::with(&Model::plain(), Vec::new(), |options, _| {
            options.subagent_runner = Some(never_content(&looks));
            change(options);
        });
        let run = Command::Run(Box::new(RunCommand {
            prompt: "finish it".into(),
            difficulty: Some(difficulty),
            ..RunCommand::default()
        }));
        let result = ended(chat.session.send(run).await);
        assert_eq!(result.summary, "reply 1");
        assert_eq!(looks.load(Ordering::Relaxed), 0);
    }
}
