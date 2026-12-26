//! The Talker hears when the Worker is stuck or gets on, and what he may do about it.

use std::sync::Arc;
use std::time::Duration;

use fl_base::BoxFuture;
use fl_base::Result;
use fl_events::event::RunRole;
use fl_events::{Command, EventKind, ToolResult};
use fl_ports::testing::FakeTool;
use fl_ports::{
    KillSignal, Subscription, TerminalEvent, TerminalSession, TerminalSnapshot, TerminalWatchEnd,
    Tool,
};
use serde_json::{Value, json};

use crate::support::*;

/// A terminal whose program says nothing.
struct Silent;

impl TerminalSession for Silent {
    fn id(&self) -> &str {
        "silent"
    }

    fn pid(&self) -> Option<u32> {
        None
    }

    fn shell_path(&self) -> &str {
        "sh"
    }

    fn write(&self, _: &str) -> Result<()> {
        Ok(())
    }

    fn resize(&self, _: u16, _: u16) -> Result<()> {
        Ok(())
    }

    fn kill(&self, _: KillSignal) {}

    fn on_event(&self, _: Arc<dyn Fn(&TerminalEvent) + Send + Sync>) -> Subscription {
        Subscription::none()
    }

    fn output_cursor(&self) -> u64 {
        0
    }

    fn output_since(&self, _: u64) -> String {
        String::new()
    }

    fn snapshot(&self) -> TerminalSnapshot {
        unreachable!("nobody looks at this terminal")
    }

    fn waits_for_input(&self) -> BoxFuture<'static, bool> {
        Box::pin(async { false })
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

/// Runs a command that ends only when its terminal is closed.
fn terminal() -> Arc<dyn Tool> {
    let mut tool = FakeTool::new("terminal", "");
    tool.answer = Arc::new(|_, context| {
        let closed = Gate::new();
        let close = closed.clone();
        let watch = context.watch_terminal.clone().expect("a watched Worker");
        let over = watch(
            Arc::new(Silent),
            Arc::new(move || {
                close.cancel();
                Box::pin(async { Ok(()) })
            }),
        );
        Box::pin(async move {
            tokio::select! {
                _ = closed.cancelled() => {}
                reason = context.signal.cancelled() => return Err(reason),
            }
            over(TerminalWatchEnd::Finished);
            Ok(ToolResult::ok("closed".to_owned()))
        })
    });
    Arc::new(tool)
}

fn control(operation: &str, incident: &Value, more: &Value) -> Turn {
    let mut args = json!({ "operation": operation, "incidentId": incident });
    for (name, value) in more.as_object().into_iter().flatten() {
        args[name] = value.clone();
    }
    call(operation, "worker", args)
}

async fn incidents(chat: &Chat) -> Value {
    chat.status().await["worker"]["watchdog"].clone()
}

#[tokio::test(start_paused = true)]
async fn a_silent_command_wakes_the_talker_and_only_its_incident_closes_it() {
    let (talker, turns) = talking(vec![start("Run it."), text("It runs.")]);
    let worker = work(vec![call("t", "terminal", json!({})), summary("It ended.")]);
    let chat = Project::new(&talker, &worker, vec![terminal()]);
    let chat = chat.open().await;
    chat.run("Run it").await;
    until("the command", || !chat.worker("tool.started").is_empty()).await;
    assert_eq!(incidents(&chat).await, json!([]));
    tokio::time::sleep(Duration::from_secs(31)).await;
    let found = incidents(&chat).await;
    assert_eq!(found[0]["kind"], "silent_pty");
    until("the Talker hears", || talker.requests().len() == 3).await;
    assert!(heard(&talker.requests()[2]).contains("Worker watchdog: silent_pty"));

    let id = &found[0]["incidentId"];
    let wrong = control("kill", &json!("another"), &Value::Null);
    assert!(!command(&chat, &talker, &turns, wrong).await.ok);
    let right = control("kill", id, &Value::Null);
    assert!(command(&chat, &talker, &turns, right).await.ok);
    until("the end", || chat.phase() == "accepted").await;
    assert_eq!(incidents(&chat).await, json!([]));
    let late = control("kill", id, &Value::Null);
    assert!(!command(&chat, &talker, &turns, late).await.ok);
}

#[tokio::test]
async fn a_worker_in_circles_starts_again_once_with_the_same_assignment() {
    let timed = json!({ "operation": "start", "task": "Check the files.", "seconds": 20 });
    let (talker, turns) = talking(vec![call("start", "worker", timed), text("It runs.")]);
    let never = Gate::new();
    let hold = never.clone();
    let worker = Model::new(move |number, _, signal| {
        let hold = hold.clone();
        Box::pin(async move {
            if number <= 3 {
                tokio::time::sleep(Duration::from_millis(20)).await;
                return Ok(call("again", "read", json!({ "path": "a.txt" })));
            }
            tokio::select! {
                _ = hold.cancelled() => Ok(summary("Checked.")),
                reason = signal.cancelled() => Err(reason),
            }
        })
    });
    let tools = vec![tool_of("read", &[RunRole::Worker])];
    let chat = Project::new(&talker, &worker, tools).open().await;
    chat.run("Read").await;
    until("the circle", || worker.requests().len() == 4).await;
    until("the Talker hears", || talker.requests().len() >= 3).await;
    let found = incidents(&chat).await;
    assert_eq!(found[0]["kind"], "doom_loop");
    assert_eq!(found[0]["cause"], "read_repeat");
    let looping = |progress: &fl_proto::task_progress::TaskProgress| {
        let attention = json!(progress)["attention"]["kind"].clone();
        attention == "looping"
    };
    assert!(chat.progress().iter().any(looping));
    let before = chat.acceptance().unwrap();

    let id = &found[0]["incidentId"];
    let again = json!({ "message": "Look at b.txt instead." });
    let restart = control("restart", id, &again);
    let result = command(&chat, &talker, &turns, restart).await;
    assert!(result.ok, "{:?}", result.error);
    until("the new run", || worker.requests().len() == 5).await;
    let request = heard(&worker.requests()[4]);
    assert!(request.contains("Look at b.txt instead."));
    assert!(request.contains("Check the files."));
    let after = chat.acceptance().unwrap();
    assert_eq!(after.task_id, before.task_id);
    assert_eq!(after.phase.as_str(), "running");
    let started = chat.worker("session.started").into_iter();
    let left: Vec<_> = started
        .map(|kind| match kind {
            EventKind::SessionStarted(started) => started.budget.unwrap().limits.wall_clock_ms,
            _ => None,
        })
        .collect();
    assert!(
        matches!(left[..], [Some(first), Some(rest)] if rest < first && first <= 20_000),
        "a new start gets no new time: {left:?}"
    );

    let second = control("restart", id, &again);
    assert!(!command(&chat, &talker, &turns, second).await.ok);
    never.cancel();
    until("the end", || chat.phase() == "accepted").await;
}

#[tokio::test(start_paused = true)]
async fn the_talker_hears_of_progress_at_a_calm_pace() {
    let release = Gate::new();
    let talker = script(vec![
        start("Two steps."),
        text("I started."),
        text("The first step is ready."),
        summary("Both steps are ready."),
    ]);
    let hold = release.clone();
    let worker = Model::new(move |number, _, _| {
        let hold = hold.clone();
        Box::pin(async move {
            if number == 1 {
                tokio::time::sleep(Duration::from_millis(60)).await;
                return Ok(call("one", "step", json!({ "path": "one.txt" })));
            }
            hold.cancelled().await;
            Ok(summary("Both."))
        })
    });
    let tools = vec![tool_of("step", &[RunRole::Worker])];
    let chat = Project::new(&talker, &worker, tools).open().await;
    chat.run("Do two steps").await;
    until("the second step", || worker.requests().len() == 2).await;
    tokio::time::sleep(Duration::from_secs(100)).await;
    assert_eq!(talker.requests().len(), 2, "too early for an update");
    tokio::time::sleep(Duration::from_secs(60)).await;
    until("the update", || chat.texts().len() == 3).await;
    let update = heard(&talker.requests()[2]);
    assert!(update.contains("Worker progress update (still running). Completed calls since last"));
    assert!(update.contains("- step (one.txt) [ok, w_"), "{update}");
    assert!(!chat.is_complete());
    // Nothing new, nothing to tell.
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(talker.requests().len(), 3);
    release.cancel();
    until("the final answer", || chat.is_complete()).await;
}

#[tokio::test]
async fn a_stop_of_the_worker_leaves_the_talker_with_the_chat() {
    let never = Gate::new();
    let talker = script(vec![start("Wait."), text("It runs."), text("I am here.")]);
    let worker = held_script(&never, Vec::new());
    let chat = Project::new(&talker, &worker, Vec::new()).open().await;
    chat.run("Begin").await;
    until("the work", || !worker.requests().is_empty()).await;
    chat.stop(true).await;
    until("the stop", || chat.phase() == "stopped").await;
    until("the chat rests", || !chat.session.is_busy()).await;
    let stopped = |kind: &EventKind| matches!(kind, EventKind::SessionFinished { .. });
    assert_eq!(
        chat.worker("session.finished")
            .iter()
            .filter(|kind| stopped(kind))
            .count(),
        1
    );
    chat.run("Are you there?").await;
    assert_eq!(chat.texts().last().unwrap(), "I am here.");
    let jobs = chat.send(Command::JobsList).await.unwrap();
    assert_eq!(jobs, json!({ "jobs": [] }));
}
