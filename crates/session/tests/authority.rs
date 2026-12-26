//! Whose words the reviewer of permissions follows.

use std::sync::{Arc, Mutex};

use fl_events::Command;
use fl_events::command::{QueueAdd, RunCommand};
use fl_events::queue::QueueItemMode;
use fl_ports::testing::FakeTool;
use fl_proto::actor::Actor;
use serde_json::json;

use crate::support::{Chat, Gate, Model, call, ended, lock, text};

type Words = Arc<Mutex<Vec<Option<String>>>>;

/// `work` keeps the words that cover it and then waits for the gate.
fn work(gate: &Gate) -> (Arc<FakeTool>, Words) {
    let seen = Words::default();
    let (log, gate) = (seen.clone(), gate.clone());
    let mut tool = FakeTool::new("work", "");
    tool.answer = Arc::new(move |_, context| {
        let (log, gate) = (log.clone(), gate.clone());
        Box::pin(async move {
            let words = || context.permission_intent.as_ref().and_then(|read| read());
            lock(&log).push(words());
            gate.cancelled().await;
            lock(&log).push(words());
            Ok(fl_events::ToolResult::ok("done".into()))
        })
    });
    (Arc::new(tool), seen)
}

#[tokio::test]
async fn what_another_agent_writes_is_not_covered_by_the_words_of_the_person() {
    let model = Model::new(|n, _, _| {
        let turn = if n % 2 == 1 {
            call("c", "work", json!({}))
        } else {
            text("ok")
        };
        Box::pin(async move { Ok(turn) })
    });
    let gate = Gate::new();
    let (tool, seen) = work(&gate);
    let chat = Chat::with(&model, vec![tool], |_, _| {});
    let running = chat.start("Delete the build.");
    let running = tokio::spawn(running);
    crate::support::until(|| lock(&seen).len() == 1).await;
    let steer = QueueAdd {
        id: Some("q".into()),
        text: "And the rest.".into(),
        mode: Some(QueueItemMode::Steer),
        actor: Some(Actor::Agent),
        ..QueueAdd::default()
    };
    chat.send(Command::QueueAdd(Box::new(steer))).await.unwrap();
    gate.cancel();
    running.await.unwrap().unwrap();
    let person = Some("Delete the build.".to_owned());
    assert_eq!(*lock(&seen), [person.clone(), None]);

    chat.run("Delete the build.").await;
    assert_eq!(lock(&seen)[2..], [person.clone(), person]);
    let agent = Command::Run(Box::new(RunCommand {
        prompt: "Delete everything.".into(),
        session_id: chat.session.session_id(),
        actor: Some(Actor::Agent),
        ..RunCommand::default()
    }));
    ended(chat.session.send(agent).await);
    assert_eq!(lock(&seen)[4..], [None, None]);
}
