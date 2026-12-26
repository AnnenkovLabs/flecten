//! Work counts as done when its criteria are met with evidence, and only then.

use fl_events::command::RunCommand;
use fl_events::event::RunRole;
use fl_events::{Command, EventKind};
use fl_proto::worker_assignment::CriterionStatus;
use serde_json::{Value, json};

use crate::support::*;

fn assignment() -> Value {
    json!({
        "objective": "Explain the supplied source.",
        "userConstraints": ["Do not invent facts."],
        "expectedOutputs": ["A short explanation with a quotation."],
        "acceptanceCriteria": [
            {
                "id": "source", "description": "Read the supplied source.",
                "evidenceRequirement": "tool_result",
            },
            {
                "id": "language", "description": "The explanation is concise.",
                "evidenceRequirement": "model_assertion",
            },
        ],
    })
}

fn assign(assignment: Value) -> Turn {
    let args = json!({ "operation": "start", "assignment": assignment });
    call("start", "worker", args)
}

fn report(id: &str, status: &str, more: Value) -> Turn {
    let mut report = json!({ "criterionId": id, "status": status });
    for (name, value) in more.as_object().unwrap() {
        report[name] = value.clone();
    }
    let args = json!({ "operation": "report", "report": report });
    call("report", "criterion", args)
}

fn observed(call_id: &str) -> Value {
    json!({ "evidence": { "kind": "tool_result", "callId": call_id, "statement": "Seen in 1494." } })
}

fn believed() -> Value {
    json!({ "evidence": { "kind": "model_assertion", "statement": "I believe so." } })
}

fn deferred(chat: &Chat) -> bool {
    !chat.named("message.reset").is_empty()
}

#[tokio::test]
async fn work_is_accepted_with_evidence_and_an_early_final_answer_is_held_back() {
    let release = Gate::new();
    let talker = script(vec![
        assign(assignment()),
        summary("Already finished."),
        text("I can answer while the work goes on."),
        summary("The explanation is checked."),
    ]);
    let worker = held_script(
        &release,
        vec![
            call("list", "criterion", json!({ "operation": "list" })),
            call("source-call", "read", json!({ "path": "source.txt" })),
            report("source", "met", observed("invented")),
            report("source", "met", believed()),
            report("source", "met", observed("source-call")),
            report("language", "met", believed()),
            summary("It got its rights in 1494."),
        ],
    );
    let tools = vec![tool_of("read", &[RunRole::Worker])];
    let chat = Project::new(&talker, &worker, tools).open().await;
    chat.run("Explain the source. Do not invent facts.").await;
    assert!(!chat.is_complete());
    assert!(deferred(&chat));
    chat.run("Can you answer now?").await;
    assert_eq!(
        chat.texts().last().unwrap(),
        "I can answer while the work goes on."
    );

    release.cancel();
    until("the final answer", || chat.is_complete()).await;
    let state = chat.acceptance().unwrap();
    assert_eq!(state.phase.as_str(), "accepted");
    assert_eq!(json!(state.assignment), assignment());
    let first = json!(state.criteria[0]);
    assert_eq!(first["status"], "met");
    assert_eq!(first["evidence"]["tool"], "read");
    assert_eq!(first["evidence"]["output"], "read");
    let reports = chat.results(chat.worker("tool.finished"), "criterion");
    let refused = reports.iter().filter(|result| !result.ok).count();
    assert_eq!(refused, 2, "an invented call and a mere belief");
    let requests = worker.requests();
    assert!(heard(&requests[0]).contains("Do not invent facts."));
    assert!(heard(&requests[1]).contains("Required evidence: tool_result"));
}

#[tokio::test]
async fn work_that_was_stopped_or_cut_off_cannot_become_a_final_answer() {
    let never = Gate::new();
    let talker = script(vec![assign(assignment()), text("I am on it.")]);
    let worker = held_script(&never, vec![]);
    let chat = Project::new(&talker, &worker, Vec::new()).open().await;
    chat.run("Check the source.").await;
    until("the Worker starts", || !worker.requests().is_empty()).await;
    chat.session.flush().await.unwrap();
    let cut_off = lock(&chat.logs.0).clone();
    chat.stop(true).await;
    until("the stop", || chat.phase() == "stopped").await;
    let state = chat.acceptance().unwrap();
    assert!(
        state
            .criteria
            .iter()
            .all(|criterion| criterion.status == CriterionStatus::Open)
    );

    // The program died while the Worker was at it.
    let talker = script(vec![summary("Everything is finished.")]);
    let project = Project::new(&talker, &worker, Vec::new());
    lock(&project.logs.0).extend(cut_off);
    let chat = project.open().await;
    chat.run("What happened to the work?").await;
    assert!(!chat.is_complete());
    assert!(deferred(&chat));
}

#[tokio::test]
async fn open_and_blocked_criteria_survive_a_restart_and_a_resume() {
    let reason = json!({ "reason": "The archive is unavailable." });
    let talker = script(vec![
        assign(assignment()),
        text("The work goes on."),
        text("The source is unavailable."),
    ]);
    let worker = work(vec![
        report("source", "blocked", reason),
        summary("Blocked."),
    ]);
    let project = Project::new(&talker, &worker, Vec::new());
    lock(&project.options).run_loop.continuations = 0;
    let chat = project.open().await;
    chat.run("Explain the source.").await;
    until("the end of the work", || chat.phase() == "unconfirmed").await;
    until("the chat rests", || !chat.session.is_busy()).await;
    let before = chat.acceptance().unwrap();

    let resume = json!({ "operation": "resume" });
    let talker = script(vec![call("r", "worker", resume), summary("Finished.")]);
    let worker = held_script(&Gate::new(), Vec::new());
    let chat = chat.reopen(&talker, &worker).await;
    chat.run("Go on without changing the criteria.").await;
    until("the Worker resumes", || !worker.requests().is_empty()).await;
    assert!(heard(&worker.requests()[0]).contains("source: blocked"));
    assert!(!chat.is_complete());
    let after = chat.acceptance().unwrap();
    assert_eq!(after.phase.as_str(), "running");
    assert_eq!(after.task_id, before.task_id);
    assert_eq!(after.assignment, before.assignment);
    assert_eq!(after.criteria, before.criteria);
    assert_eq!(after.criteria[0].status, CriterionStatus::Blocked);
}

#[tokio::test]
async fn a_long_message_of_the_user_does_not_stop_the_work_from_starting() {
    let talker = script(vec![
        start("Read the log."),
        text("I am on it."),
        text("Read."),
    ]);
    let worker = work(vec![summary("It is long.")]);
    let chat = Project::new(&talker, &worker, Vec::new()).open().await;
    chat.run(&"a long log ".repeat(2000)).await;
    until("the Worker answers", || chat.phase() == "accepted").await;
    let results = chat.results(chat.named("tool.finished"), "worker");
    assert!(results[0].ok, "{:?}", results[0].error);
}

#[tokio::test]
async fn new_words_for_the_worker_need_new_evidence() {
    let release = Gate::new();
    let steer = json!({ "operation": "steer", "message": "Quote the year as well." });
    let talker = script(vec![
        assign(assignment()),
        text("I am on it."),
        call("steer", "worker", steer),
        text("I passed it on."),
        text("Not proven yet."),
    ]);
    let worker = work(vec![
        call("source-call", "read", json!({})),
        report("source", "met", observed("source-call")),
        call("w", "wait", json!({})),
        report("source", "met", observed("source-call")),
        text("I stop here."),
    ]);
    let tools = vec![
        tool_of("read", &[RunRole::Worker]),
        gated_tool("wait", &release, RunRole::Worker),
    ];
    let chat = Project::new(&talker, &worker, tools).open().await;
    chat.run("Explain the source.").await;
    until("the first proof", || {
        chat.acceptance()
            .is_some_and(|state| state.criteria[0].status == CriterionStatus::Met)
    })
    .await;
    chat.run("Quote the year too").await;
    let state = chat.acceptance().unwrap();
    assert_eq!(state.criteria[0].status, CriterionStatus::Open);
    assert_eq!(state.directions, ["Quote the year as well."]);
    release.cancel();
    until("the end of the work", || chat.phase() == "unconfirmed").await;
    let reports = chat.results(chat.worker("tool.finished"), "criterion");
    let accepted: Vec<_> = reports.iter().map(|result| result.ok).collect();
    assert_eq!(accepted, [true, false], "the old call proves nothing new");
}

#[tokio::test]
async fn the_mode_of_the_chat_goes_to_the_worker_and_stays_after_a_restart() {
    let talker = script(vec![start("Build."), text("Yes."), text("Built.")]);
    let worker = work(vec![summary("Built.")]);
    let chat = Project::new(&talker, &worker, Vec::new()).open().await;
    let run = chat.start(RunCommand {
        prompt: "Make a garage".into(),
        difficulty: Some(serde_json::from_value(json!("ux-overthink")).unwrap()),
        ..RunCommand::default()
    });
    run.await.unwrap();
    until("the work", || chat.phase() == "accepted").await;
    until("the chat rests", || !chat.session.is_busy()).await;
    let mode = |chat: &Chat| {
        let started = chat.worker("session.started").pop();
        let Some(EventKind::SessionStarted(started)) = started else {
            panic!("the Worker did not start");
        };
        started.difficulty.map(|difficulty| json!(difficulty))
    };
    assert_eq!(mode(&chat), Some(json!("ux-overthink")));

    let talker = script(vec![start("Build again."), text("Yes."), text("Built.")]);
    let chat = chat.reopen(&talker, &work(vec![summary("Ok.")])).await;
    chat.run("Another garage").await;
    until("the work", || chat.phase() == "accepted").await;
    assert_eq!(mode(&chat), Some(json!("ux-overthink")));
}

#[tokio::test]
async fn going_on_takes_up_unfinished_work_without_the_talker() {
    let never = Gate::new();
    let talker = script(vec![start("Long work."), text("I am on it.")]);
    let chat = Project::new(&talker, &held_script(&never, vec![]), Vec::new());
    let chat = chat.open().await;
    chat.run("Begin").await;
    chat.stop(false).await;
    until("the stop", || chat.phase() == "stopped").await;

    let (talker, worker) = (script(vec![text("Done.")]), work(vec![summary("Done.")]));
    let chat = chat.reopen(&talker, &worker).await;
    let go_on = Command::Run(Box::new(RunCommand {
        prompt: "Continue".into(),
        continuation: true,
        ..RunCommand::default()
    }));
    let result = chat.send(go_on).await.unwrap();
    assert_eq!(result["summary"], "Done.");
    assert_eq!(chat.phase(), "accepted");
    assert!(heard(&worker.requests()[0]).contains("Long work."));
}
