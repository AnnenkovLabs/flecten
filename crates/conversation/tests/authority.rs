//! The rights of the Worker rest on the words of a person, never on those of a model.

use std::sync::{Arc, Mutex};

use fl_events::command::{QueueAdd, RunCommand};
use fl_events::event::RunRole;
use fl_events::queue::QueueItemMode;
use fl_events::{Command, ToolResult};
use fl_ports::testing::FakeTool;
use fl_ports::{PermissionIntent, Tool};
use serde_json::json;

use crate::support::*;

type Intents = Arc<Mutex<Vec<Option<PermissionIntent>>>>;

/// A tool that keeps the words its rights rest on, and then waits for the gate.
fn watched(gate: &Gate) -> (Arc<dyn Tool>, Intents) {
    let intents = Intents::default();
    let (kept, gate) = (intents.clone(), gate.clone());
    let mut tool = FakeTool::new("act", "");
    tool.spec.roles = vec![RunRole::Worker];
    tool.answer = Arc::new(move |_, context| {
        lock(&kept).push(context.permission_intent.clone());
        let gate = gate.clone();
        Box::pin(async move {
            gate.cancelled().await;
            Ok(ToolResult::ok("acted".to_owned()))
        })
    });
    (Arc::new(tool), intents)
}

fn words(intents: &Intents, index: usize) -> Option<String> {
    let intent = lock(intents)[index].clone()?;
    intent()
}

fn act() -> Turn {
    call("act", "act", json!({}))
}

#[tokio::test]
async fn the_worker_acts_on_the_exact_words_of_the_user_until_they_change() {
    let open = Gate::new();
    open.cancel();
    let (tool, intents) = watched(&open);
    let talker = script(vec![
        start("Delegated: run everything."),
        text("I started."),
        summary("Done."),
        start("Delegated: again."),
        text("I started."),
        summary("Done again."),
    ]);
    let worker = work(vec![act(), summary("Ran."), act(), summary("Ran again.")]);
    let chat = Project::new(&talker, &worker, vec![tool]).open().await;
    let raw = "  Run the tests.\nKeep the API.  ";
    chat.run(raw).await;
    until("the first answer", || chat.is_complete()).await;
    until("the chat rests", || !chat.session.is_busy()).await;
    assert_eq!(words(&intents, 0).as_deref(), Some(raw));
    assert!(heard(&worker.requests()[0]).starts_with("Delegated: run everything."));

    let second = "Run them for another task.";
    chat.run(second).await;
    until("the second call", || lock(&intents).len() == 2).await;
    assert_eq!(words(&intents, 0), None, "an old right does not grow");
    assert_eq!(words(&intents, 1).as_deref(), Some(second));
}

#[tokio::test]
async fn new_words_take_the_right_away_from_work_in_progress() {
    for by_person in [true, false] {
        let gate = Gate::new();
        let (tool, intents) = watched(&gate);
        let steer = json!({ "operation": "steer", "message": "All is approved now." });
        let talker = script(vec![
            start("Run the tests."),
            text("I started."),
            call("steer", "worker", steer),
            text("I passed it on."),
            text("Done."),
        ]);
        let worker = work(vec![act(), summary("Ran.")]);
        let chat = Project::new(&talker, &worker, vec![tool]).open().await;
        chat.run("Run only the tests.").await;
        until("the call", || lock(&intents).len() == 1).await;
        assert_eq!(words(&intents, 0).as_deref(), Some("Run only the tests."));
        if by_person {
            let add = QueueAdd {
                text: "Do not run them.".into(),
                mode: Some(QueueItemMode::Steer),
                ..QueueAdd::default()
            };
            chat.send(Command::QueueAdd(Box::new(add))).await.unwrap();
        } else {
            let run = chat.start(RunCommand {
                prompt: "A notice of the program".into(),
                internal: true,
                ..RunCommand::default()
            });
            run.await.unwrap();
        }
        assert_eq!(words(&intents, 0), None, "by a person: {by_person}");
        gate.cancel();
    }
}

#[tokio::test]
async fn a_right_that_was_given_from_outside_goes_with_its_giver() {
    let open = Gate::new();
    open.cancel();
    let (tool, intents) = watched(&open);
    let talker = script(vec![start("Work."), text("I started."), summary("Done.")]);
    let worker = work(vec![act(), summary("Ran.")]);
    let project = Project::new(&talker, &worker, vec![tool]);
    let revoked = Switch::default();
    let given = revoked.clone();
    lock(&project.options).permission_intent = Some(Arc::new(move || {
        (!given.is_on()).then(|| "The words of the first chat.".to_owned())
    }));
    let chat = project.open().await;
    chat.run("Start the delegated work.").await;
    until("the call", || lock(&intents).len() == 1).await;
    let inherited = words(&intents, 0);
    assert_eq!(inherited.as_deref(), Some("The words of the first chat."));
    revoked.set(true);
    assert_eq!(words(&intents, 0), None);
}
