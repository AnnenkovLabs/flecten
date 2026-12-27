//! Twin looks at the work as the user would, beside the chat and never in its way.

use std::sync::{Arc, Mutex};

use fl_base::Error;
use fl_conversation::{TwinDriver, TwinHost, conversation_budget};
use fl_events::command::{RunCommand, StopMode};
use fl_events::event::RunRole;
use fl_events::{Command, Event, EventKind};
use fl_ports::testing::{ScriptedProvider, session_options, tool_limits};
use fl_proto::actor::Actor;
use fl_proto_services::twin::TwinPhase;
use fl_proto_services::twin_activity::TwinActivityState;
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::{Value, json};

use crate::support::*;

/// A driver without a chat: it hears invented events and keeps what it wants to send.
struct Watched {
    driver: TwinDriver,
    sent: Arc<Mutex<Vec<Command>>>,
}

fn event(value: Value) -> Event {
    let mut value = value;
    value["sessionId"] = "chat".into();
    serde_json::from_value(value).expect("an event")
}

impl Watched {
    fn new(twin: &Arc<Watcher>) -> Self {
        let registry = Registry::new(Vec::new(), RegistryOptions::new(tool_limits()));
        let folder = std::path::Path::new("project");
        let options = session_options(folder, ScriptedProvider::new(Vec::new()), registry);
        let sent = Arc::<Mutex<Vec<Command>>>::default();
        let kept = sent.clone();
        let host = TwinHost {
            twin: Some(twin.clone()),
            session_id: Arc::new(|| "chat".to_owned()),
            ledger: conversation_budget(&options, &[]),
            emit: Arc::new(|_| {}),
            send_to_chat: Arc::new(move |command| {
                lock(&kept).push(command);
                Box::pin(async { Ok(()) })
            }),
            send_to_worker: None,
            is_worker_running: None,
            on_main_final: None,
        };
        let driver = TwinDriver::new(host, &[]);
        Self { driver, sent }
    }

    fn say(&self, prompt: &str) {
        self.driver.note(&event(json!({
            "type": "session.started", "provider": "test", "model": "test", "prompt": prompt,
        })));
    }

    fn step(&self, path: &str) {
        self.driver.note(&event(json!({
            "type": "tool.finished", "result": { "ok": true, "output": "" },
            "call": { "id": path, "name": "edit", "args": { "path": path } },
        })));
    }

    fn finish(&self) {
        self.driver.note(&event(json!({
            "type": "session.finished",
            "result": {
                "sessionId": "chat", "pass": true, "stopReason": "done", "summary": "Done",
                "turns": 1, "usage": { "input": 1, "output": 1, "cached": 0 },
            },
        })));
    }

    async fn rests(&self) {
        until("Twin rests", || !self.driver.is_busy()).await;
    }
}

fn passes(entries: usize) -> Arc<Watcher> {
    Watcher::new(entries, |_, _, _| {
        Box::pin(async { Ok(decision(json!({}))) })
    })
}

#[tokio::test]
async fn twin_speaks_before_the_work_only_with_cases_to_speak_from() {
    let silent = passes(0);
    let watched = Watched::new(&silent);
    watched.say("make a menu");
    watched.rests().await;
    assert!(silent.looks().is_empty());

    let twin = Watcher::new(3, |_, _, _| {
        Box::pin(async {
            Ok(decision(json!({
                "verdict": "revise", "voice": "Keep it short.",
                "areas": [{ "type": "texts", "subtype": "menus" }],
            })))
        })
    });
    let watched = Watched::new(&twin);
    watched.say("make a menu");
    until("the note", || !lock(&watched.sent).is_empty()).await;
    assert_eq!(twin.looks()[0].phase, TwinPhase::Prepare);
    let Command::QueueAdd(note) = lock(&watched.sent)[0].clone() else {
        panic!("the note goes into the running turn");
    };
    assert!(note.text.contains("Keep it short."));
    assert_eq!(note.actor, Some(Actor::Twin));
    watched.finish();
    until("the last look", || twin.looks().len() == 2).await;
    assert_eq!(twin.looks()[1].phase, TwinPhase::Final);
    // What the chat is about carries over to the next look.
    let areas = json!(twin.looks()[1].areas);
    assert_eq!(areas, json!([{ "type": "texts", "subtype": "menus" }]));
}

#[tokio::test]
async fn a_remark_about_work_that_moved_on_is_checked_again() {
    let release = Gate::new();
    let open = release.clone();
    let twin = Watcher::new(0, move |number, _, _| {
        let open = open.clone();
        Box::pin(async move {
            if number > 1 {
                return Ok(decision(json!({})));
            }
            open.cancelled().await;
            let angry = json!({ "verdict": "revise", "voice": "The gaps differ.",
                "emotion": "angry" });
            Ok(decision(angry))
        })
    });
    let watched = Watched::new(&twin);
    watched.say("make a menu");
    for index in 0..6 {
        watched.step(&format!("file-{index}"));
    }
    until("the first look", || twin.looks().len() == 1).await;
    watched.step("fixed-meanwhile");
    release.cancel();
    until("the second look", || twin.looks().len() == 2).await;
    let second = &twin.looks()[1];
    assert!(second.directive.contains("1 more step(s)"));
    assert!(second.directive.contains("The gaps differ."));
    assert!(second.since.is_some());
    watched.rests().await;
    assert!(lock(&watched.sent).is_empty(), "it was fixed meanwhile");
}

#[tokio::test]
async fn a_twin_switched_off_while_looking_says_nothing_and_a_line_teaches_nothing() {
    let release = Gate::new();
    let open = release.clone();
    let twin = Watcher::new(1, move |_, _, _| {
        let open = open.clone();
        Box::pin(async move {
            open.cancelled().await;
            Ok(decision(
                json!({ "verdict": "revise", "voice": "Redo it." }),
            ))
        })
    });
    let watched = Watched::new(&twin);
    watched.driver.note(&event(json!({
        "type": "session.started", "provider": "test", "model": "test",
        "prompt": "a task the line wrote", "origin": "lines",
    })));
    watched.finish();
    until("the look", || twin.looks().len() == 1).await;
    twin.off.store(true, std::sync::atomic::Ordering::SeqCst);
    release.cancel();
    watched.rests().await;
    assert!(lock(&watched.sent).is_empty());
    assert!(lock(&twin.episodes).is_empty());
}

#[tokio::test]
async fn twin_sets_his_own_pace() {
    let twin = Watcher::new(0, |number, _, _| {
        let pace = if number == 1 { 2 } else { 60 };
        Box::pin(async move { Ok(decision(json!({ "lookAgainAfter": pace }))) })
    });
    let watched = Watched::new(&twin);
    watched.say("make a menu");
    for (steps, looks) in [(5, 0), (1, 1), (2, 2), (30, 2)] {
        for index in 0..steps {
            watched.step(&format!("f-{index}"));
        }
        until("the look", || twin.looks().len() >= looks).await;
        watched.rests().await;
        assert_eq!(twin.looks().len(), looks);
    }
}

#[tokio::test]
async fn every_message_is_learned_with_its_work() {
    let twin = passes(0);
    let watched = Watched::new(&twin);
    for message in ["add a light", "a bit brighter"] {
        watched.say(message);
        watched.step("led.ts");
        watched.finish();
    }
    until("the lessons", || lock(&twin.episodes).len() == 2).await;
    let episodes = lock(&twin.episodes).clone();
    assert_eq!(episodes[0].text, "add a light");
    assert_eq!(episodes[1].text, "a bit brighter");
    assert_eq!(episodes[1].before.as_deref(), Some("edit: path=led.ts"));
    let after = episodes[1].after.as_deref().unwrap();
    assert!(after.contains("edit: path=led.ts"));
}

#[tokio::test]
async fn a_picked_option_counts_as_taste_with_the_options_it_beat() {
    let twin = passes(0);
    let watched = Watched::new(&twin);
    watched.say("make a menu");
    for value in [
        json!({ "type": "question.requested", "question": { "id": "q", "createdAt": 0,
            "questions": [{ "id": "style", "header": "Style", "question": "Which layout?",
                "options": [{ "label": "Tabs" }, { "label": "Sidebar" }] }] } }),
        json!({ "type": "question.resolved", "resolution": { "id": "q", "status": "answered",
            "answers": [{ "id": "style", "values": ["Sidebar"] }] } }),
    ] {
        watched.driver.note(&event(value));
    }
    watched.finish();
    let picked = "Asked: Which layout?\nI chose: Sidebar\nOver: Tabs";
    until("the lesson", || {
        lock(&twin.episodes)
            .iter()
            .any(|episode| episode.text == picked)
    })
    .await;
}

fn activity(chat: &Chat, state: TwinActivityState) -> bool {
    chat.named("twin.activity").iter().any(|kind| match kind {
        EventKind::TwinActivity { activity } => activity.state == state,
        _ => false,
    })
}

#[tokio::test]
async fn the_result_is_shown_before_twin_answers_and_his_remark_comes_as_a_message() {
    let release = Gate::new();
    let open = release.clone();
    let twin = Watcher::new(0, move |number, _, _| {
        let open = open.clone();
        Box::pin(async move {
            if number > 1 {
                return Ok(decision(json!({ "voice": "Now it is there." })));
            }
            open.cancelled().await;
            Ok(decision(json!({
                "verdict": "revise", "voice": "I asked for a heading.",
                "instructions": "Add the heading.", "emotion": "angry",
            })))
        })
    });
    let talker = script(vec![
        start("Add a heading."),
        text("I started."),
        summary("The screen is built."),
        start("Add the missing heading."),
        text("I add it."),
        summary("The heading is there."),
    ]);
    let worker = work(vec![summary("A draft."), summary("Added the heading.")]);
    let project = Project::new(&talker, &worker, Vec::new()).with_twin(&twin);
    let chat = project.open().await;
    chat.run("Add a heading").await;
    let shows = |text: &str| chat.texts().iter().any(|shown| shown == text);
    until("the result", || shows("The screen is built.")).await;
    let looks = twin.looks();
    assert_eq!(looks.len(), 1);
    assert_eq!(looks[0].phase, TwinPhase::Final);
    assert_eq!(looks[0].chat_id.as_deref(), Some("chat"));
    assert!(looks[0].result.as_deref().unwrap().contains("A draft."));
    assert_eq!(chat.phase(), "accepted");
    assert!(chat.progress().iter().all(|progress| progress.value < 1.0));

    release.cancel();
    until("the second result", || shows("The heading is there.")).await;
    until("the second look", || twin.looks().len() == 2).await;
    let by_twin = |kind: &EventKind| match kind {
        EventKind::SessionStarted(started) => started.actor == Some(Actor::Twin),
        _ => false,
    };
    assert!(chat.named("session.started").iter().any(by_twin));
    assert!(heard(&talker.requests()[3]).contains("I asked for a heading."));
    until("the full bar", || {
        chat.progress().last().is_some_and(|last| last.reviewed)
    })
    .await;
    assert_eq!(chat.progress().last().unwrap().value, 1.0);
    assert!(!activity(&chat, TwinActivityState::Cancelled));
}

#[tokio::test]
async fn a_twin_that_cannot_answer_leaves_finished_work_finished() {
    let twin = Watcher::new(0, |_, _, _| {
        Box::pin(async { Err(Error::internal("provider returned 502")) })
    });
    let talker = script(vec![start("Do it."), text("I started."), summary("Done.")]);
    let worker = work(vec![summary("Done.")]);
    let project = Project::new(&talker, &worker, Vec::new()).with_twin(&twin);
    let chat = project.open().await;
    chat.run("Do it").await;
    until("the result", || chat.is_complete()).await;
    until("the failure", || activity(&chat, TwinActivityState::Error)).await;
    assert_eq!(chat.status().await["worker"]["result"]["pass"], true);
}

#[tokio::test]
async fn a_remark_in_the_middle_steers_only_the_worker() {
    let looked = Gate::new();
    let seen = looked.clone();
    let twin = Watcher::new(0, move |_, input, _| {
        let is_middle = input.phase == TwinPhase::Checkpoint;
        let seen = seen.clone();
        Box::pin(async move {
            if !is_middle {
                return Ok(decision(json!({})));
            }
            seen.cancel();
            Ok(decision(json!({
                "verdict": "revise", "voice": "Too many files.",
                "instructions": "Keep everything in one file.", "emotion": "angry",
            })))
        })
    });
    let talker = script(vec![
        start("Create files."),
        text("I started."),
        summary("Done."),
    ]);
    let mut turns: Vec<_> = (0..6)
        .map(|index| call(&format!("w{index}"), "write", json!({ "path": index })))
        .collect();
    turns.push(call("wait", "wait", json!({})));
    turns.push(summary("It is one file now."));
    let worker = work(turns);
    let release = Gate::new();
    let tools = vec![
        tool_of("write", &[RunRole::Worker]),
        gated_tool("wait", &release, RunRole::Worker),
    ];
    let project = Project::new(&talker, &worker, tools).with_twin(&twin);
    let chat = project.open().await;
    chat.run("Make the files").await;
    let directed = || {
        let state = chat.acceptance().unwrap();
        state
            .directions
            .iter()
            .any(|direction| direction.contains("Keep everything in one file."))
    };
    until("the remark", directed).await;
    release.cancel();
    until("the final answer", || chat.is_complete()).await;
    assert!(heard(&worker.requests()[7]).contains("Keep everything in one file."));
    assert!(!heard(&talker.requests()[2]).contains("Too many files."));
    assert!(chat.named("steer.applied").is_empty());
}

async fn a_stop_ends_the_look(project: Project) {
    let project = project.with_twin(&Watcher::new(0, |_, _, signal| {
        Box::pin(async move { Err(signal.cancelled().await) })
    }));
    let chat = project.open().await;
    chat.run("Do the task").await;
    until("the look", || activity(&chat, TwinActivityState::Running)).await;
    assert_eq!(chat.status().await["twin"]["running"], true);
    let stop = Command::Stop {
        mode: Some(StopMode::Graceful),
        worker_only: false,
    };
    chat.send(stop).await.unwrap();
    assert_eq!(chat.status().await["twin"]["running"], false);
    until("the end of the look", || {
        activity(&chat, TwinActivityState::Cancelled)
    })
    .await;
}

#[tokio::test]
async fn a_stop_ends_the_look_of_twin_at_a_worker() {
    let talker = script(vec![start("Do it."), text("I started."), text("Done.")]);
    let worker = work(vec![summary("Done.")]);
    a_stop_ends_the_look(Project::new(&talker, &worker, Vec::new())).await;
}

#[tokio::test]
async fn a_stop_ends_the_look_of_twin_at_a_single_agent() {
    let model = script(vec![summary("Done.")]);
    a_stop_ends_the_look(Project::single(&model, Vec::new())).await;
}

#[tokio::test]
async fn a_revision_of_a_single_agent_stays_in_its_chat() {
    let twin = Watcher::new(0, |number, _, _| {
        Box::pin(async move {
            if number > 1 {
                return Ok(decision(json!({ "voice": "One screen, good." })));
            }
            Ok(decision(json!({
                "verdict": "revise", "voice": "I asked for one screen.",
                "instructions": "Make it one screen.", "emotion": "angry",
            })))
        })
    });
    let model = script(vec![summary("Five steps."), summary("One screen.")]);
    let project = Project::single(&model, Vec::new()).with_twin(&twin);
    let opener = Arc::new(project.opener);
    // A new chat has no id before its first run.
    let session = opener.open(None).await.unwrap();
    let chat = Chat::listen(session, project.logs, project.dir);
    let run = chat.session.send(Command::Run(Box::new(RunCommand {
        prompt: "Make a checkout".into(),
        session_id: Some("mine".into()),
        ..RunCommand::default()
    })));
    run.await.unwrap();
    until("the approval", || activity(&chat, TwinActivityState::Pass)).await;
    let events = chat.events();
    assert!(events.iter().all(|event| event.session_id == "mine"));
    assert_eq!(chat.named("session.started").len(), 2);
    assert_eq!(twin.looks().len(), 2);
    let second = heard(&model.requests()[1]);
    for part in ["Make a checkout", "Five steps.", "I asked for one screen."] {
        assert!(second.contains(part), "{second}");
    }
    until("the full bar", || {
        chat.progress().last().is_some_and(|last| last.reviewed)
    })
    .await;
}
