//! How the work ends when it is not simply done, and what its pace changes.

use std::sync::Arc;
use std::time::Duration;

use fl_events::EventKind;
use fl_events::event::{RetryFailureKind, RunRole};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::worker_assignment::CriterionStatus;
use serde_json::{Value, json};

use crate::support::*;

fn paced(more: Value) -> Turn {
    let mut args = json!({ "operation": "start", "task": "Check the files." });
    for (name, value) in more.as_object().unwrap() {
        args[name] = value.clone();
    }
    call("start", "worker", args)
}

/// Lets the loop of the Worker tell this before or after its run.
fn told(project: &mut Project, before: Option<EventKind>, after: Option<EventKind>) {
    project.opener.parts.session.run_agent = Arc::new(move |agent| {
        let emit = agent.options.base.emit.clone();
        let own = agent.options.base.role == Some(RunRole::Worker);
        let (before, after) = (
            before.clone().filter(|_| own),
            after.clone().filter(|_| own),
        );
        Box::pin(async move {
            before.into_iter().for_each(|event| emit(event));
            let result = agent_loop(agent).await;
            after.into_iter().for_each(|event| emit(event));
            result
        })
    });
}

async fn result(chat: &Chat) -> Value {
    chat.status().await["worker"]["result"].clone()
}

#[tokio::test]
async fn an_end_that_did_not_reach_the_goal_is_never_accepted() {
    let table = [
        ("page_blocked", false),
        ("goal_blocked", false),
        ("goal_no_progress", false),
        ("repetition_loop", false),
        ("completion_deferred", false),
        ("completion_missing", false),
        ("end", true),
    ];
    for (reason, accepted) in table {
        let talker = script(vec![start("Read it."), text("I look."), text("I see.")]);
        let worker = work(vec![text("Next I will read the source.")]);
        let mut project = Project::new(&talker, &worker, Vec::new());
        let ended = EventKind::TurnFinished {
            turn: 1,
            reason: reason.to_owned(),
        };
        told(&mut project, None, Some(ended));
        let chat = project.open().await;
        chat.run("Read it").await;
        until("the Talker hears", || talker.requests().len() == 3).await;
        let phase = if accepted { "accepted" } else { "unconfirmed" };
        assert_eq!(chat.phase(), phase, "{reason}");
        assert_eq!(result(&chat).await["pass"], accepted, "{reason}");
        let criterion = &chat.acceptance().unwrap().criteria[0];
        assert_eq!(
            criterion.status == CriterionStatus::Met,
            accepted,
            "{reason}"
        );
        until("the chat rests", || !chat.session.is_busy()).await;
        let done = |kind: &EventKind| match kind {
            EventKind::WorkerAcceptance { acceptance } => acceptance.phase.as_str() == "accepted",
            _ => false,
        };
        assert_eq!(chat.named("worker.acceptance").iter().any(done), accepted);
    }
}

#[tokio::test]
async fn the_time_of_the_work_ends_a_request_and_is_no_success() {
    let talker = script(vec![paced(json!({ "seconds": 1 })), text("I look.")]);
    let worker = held_script(&Gate::new(), Vec::new());
    let chat = Project::new(&talker, &worker, Vec::new()).open().await;
    chat.run("One second").await;
    until("the end", || !chat.session.is_busy()).await;
    let result = result(&chat).await;
    assert_eq!(result["stopReason"], "budget");
    assert_eq!(result["pass"], false);
    assert_eq!(chat.phase(), "unconfirmed");
}

#[tokio::test]
async fn a_sprint_lowers_only_the_reasoning_of_the_worker_and_its_time_stops_nothing() {
    let sprint = paced(json!({ "mode": "sprint", "seconds": 1 }));
    let talker = script(vec![sprint, text("I look."), summary("Checked.")]);
    let worker = Model::new(|_, _, _| {
        Box::pin(async {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            Ok(summary("Checked."))
        })
    });
    let project = Project::new(&talker, &worker, Vec::new());
    lock(&project.options).reasoning = Some(ReasoningEffort::High);
    let chat = project.open().await;
    chat.run("Be quick").await;
    until("the end", || chat.phase() == "accepted").await;
    assert_ne!(result(&chat).await["stopReason"], "budget");
    let request = &worker.requests()[0];
    assert_eq!(request.reasoning, Some(ReasoningEffort::Medium));
    assert!(heard(request).contains("## Sprint"));
    let asked = &talker.requests()[0];
    assert_eq!(asked.reasoning, Some(ReasoningEffort::None));
    assert_eq!(heard(asked), "Be quick");
}

#[tokio::test]
async fn a_limit_of_the_provider_is_told_and_cannot_be_skipped_with_a_restart() {
    let until_then = fl_base::time::now_ms() + 30_000;
    let id = Arc::new(std::sync::Mutex::new(Value::Null));
    let known = id.clone();
    let talker = Model::new(move |number, _, _| {
        let id = lock(&known).clone();
        Box::pin(async move {
            Ok(match number {
                1 => start("Check the files."),
                4 => {
                    let args = json!({
                        "operation": "restart", "incidentId": id, "message": "Try again",
                    });
                    call("restart", "worker", args)
                }
                _ => text("I look."),
            })
        })
    });
    let worker = held_script(&Gate::new(), Vec::new());
    let mut project = Project::new(&talker, &worker, Vec::new());
    let limited = EventKind::ProviderRetry {
        kind: RetryFailureKind::RateLimit,
        attempt: 1,
        delay_ms: 30_000,
        until: until_then,
        reason: "Throttled".into(),
    };
    told(&mut project, Some(limited), None);
    let chat = project.open().await;
    chat.run("Check").await;
    until("the Talker hears", || {
        let requests = talker.requests();
        let told = |request| heard(request).contains("Worker watchdog: rate_limit retry at ");
        requests.iter().any(told)
    })
    .await;
    until("the Talker rests", || !chat.session.peek().running).await;
    let found = chat.status().await["worker"]["watchdog"][0].clone();
    assert_eq!(found["kind"], "rate_limit");
    assert_eq!(found["attempt"], 1);
    assert_eq!(found["until"], until_then);
    *lock(&id) = found["incidentId"].clone();
    while talker.requests().len() < 3 {
        chat.run("And now?").await;
    }
    chat.run("Try again").await;
    let controls = chat.results(chat.named("tool.finished"), "worker");
    assert!(!controls.last().unwrap().ok);
    assert_eq!(controls.len(), 2);
    assert_eq!(worker.requests().len(), 1);
    chat.stop(false).await;
    assert_eq!(chat.status().await["worker"]["watchdog"], json!([]));
}
