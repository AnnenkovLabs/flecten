//! Background commands: what the thread shows and what the model hears.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use fl_events::command::RunCommand;
use fl_events::hooks::{HookDefinition, HookName, HookOutcome};
use fl_events::{Command, EventKind};
use serde_json::json;

use crate::support::{Chat, Gate, Hooks, Model, ended, lock, until};

fn notices(chat: &Chat) -> Vec<String> {
    let told = |event: fl_events::Event| match event.kind {
        EventKind::NoticeApplied(notice) => Some(notice.text),
        _ => None,
    };
    chat.events().into_iter().filter_map(told).collect()
}

#[tokio::test]
async fn the_end_of_a_command_waits_for_the_next_run_and_is_told_once() {
    let chat = Chat::new(&Model::plain());
    chat.run("start it").await;
    chat.jobs.begin("job-1", "sleep 1");
    chat.heard("job.started", 1).await;
    assert_eq!(chat.session.peek().jobs, 1);
    let listed = chat.send(Command::JobsList).await.unwrap();
    assert_eq!(listed["jobs"][0]["command"], "sleep 1");
    chat.jobs.finish("job-1", "all good");
    chat.heard("job.finished", 1).await;
    assert!(notices(&chat).is_empty());
    chat.run("and now").await;
    chat.run("again").await;
    let notices = notices(&chat);
    assert_eq!(notices.len(), 1);
    assert!(
        notices[0].contains("job-1") && notices[0].contains("all good"),
        "{}",
        notices[0]
    );
}

#[tokio::test]
async fn another_task_does_not_hear_of_the_command() {
    let model = Model::plain();
    let chat = Chat::new(&model);
    let first = chat.run("start the build").await.session_id;
    chat.jobs.begin("job-1", "sleep 1");
    chat.jobs.finish("job-1", "all good");
    chat.heard("job.finished", 1).await;
    for (task, prompt, told) in [(None, "unrelated", 0), (Some(first), "back", 1)] {
        let run = RunCommand {
            prompt: prompt.into(),
            session_id: task,
            ..RunCommand::default()
        };
        ended(chat.session.send(Command::Run(Box::new(run))).await);
        assert_eq!(notices(&chat).len(), told, "{prompt}");
    }
    assert_eq!(model.requests()[1].messages.len(), 1);
}

#[tokio::test]
async fn the_end_of_a_command_with_one_endless_line_is_told_in_short() {
    let chat = Chat::new(&Model::plain());
    chat.run("start it").await;
    chat.jobs.begin("job-1", "sleep 1");
    let log = format!("first\n{}last", "ї".repeat(400_000));
    chat.jobs.finish("job-1", &log);
    chat.run("and now").await;
    let notices = notices(&chat);
    assert!(notices[0].len() < 9000, "{}", notices[0].len());
    assert!(notices[0].contains("first") && notices[0].contains("last"));
}

#[tokio::test]
async fn a_command_that_ends_during_a_run_is_told_in_it() {
    let (started, release) = (Gate::new(), Gate::new());
    let chat = Chat::new(&Model::held(&started, &release));
    let running = chat.start("start it");
    started.cancelled().await;
    chat.jobs.begin("job-1", "sleep 1");
    chat.jobs.finish("job-1", "all good");
    release.cancel();
    ended(running.await);
    assert_eq!(notices(&chat).len(), 1);
    assert_eq!(chat.count("session.started"), 1);
}

#[tokio::test]
async fn a_finished_command_runs_the_notification_hooks_between_runs_too() {
    let hooks = Arc::new(Hooks {
        answer: Box::new(|_, _| HookOutcome::default()),
        asked: Mutex::default(),
    });
    let runner = hooks.clone();
    let chat = Chat::with(&Model::plain(), Vec::new(), |options, parts| {
        let hook = HookDefinition {
            configuration: serde_json::from_value(json!({ "type": "command", "command": "true" }))
                .unwrap(),
            source: None,
        };
        options.hooks = [(HookName::Notification, vec![hook])].into();
        parts.hooks = Arc::new(move |_, _| runner.clone());
    });
    chat.run("start it").await;
    chat.jobs.begin("job-1", "sleep 1");
    chat.jobs.finish("job-1", "all good");
    let told = || {
        let asked = lock(&hooks.asked);
        asked
            .iter()
            .any(|(name, _)| *name == HookName::Notification)
    };
    until(told).await;
}

#[tokio::test]
async fn an_unknown_command_is_not_stopped() {
    let chat = Chat::new(&Model::plain());
    let stop = |id: &str| Command::JobsStop { id: id.into() };
    assert_eq!(
        chat.send(stop("job-9")).await.unwrap(),
        json!({ "job": null })
    );
    chat.run("start it").await;
    chat.jobs.begin("job-1", "sleep 1");
    assert_eq!(
        chat.send(stop("job-1")).await.unwrap()["job"]["status"],
        "stopped"
    );
}

#[tokio::test]
async fn an_open_terminal_passes_to_the_next_handle_of_the_chat() {
    let model = Model::plain();
    let open = || {
        Chat::with(&model, Vec::new(), |options, _| {
            options.session_id = Some("s_terminal".into());
        })
    };
    let first = open();
    assert!(!first.session.release().await);
    assert!(first.jobs.is_closed());
    let second = open();
    second.jobs.terminal.store(true, Ordering::SeqCst);
    assert!(second.session.release().await);
    assert!(!second.jobs.is_closed());
    let third = open();
    third.session.dispose().await;
    assert!(second.jobs.is_closed() && !third.jobs.is_closed());
}
