use std::sync::{Arc, Mutex};

use fl_atlas::lines::Delegate;
use fl_base::time;
use fl_lines::{Approval, critical};
use fl_ports::testing::text_turn;
use fl_proto_services::lines_acts::LinesAct;
use serde_json::{Value, json};

use crate::support::{Stage, call, lock, row, status};

#[test]
fn only_outside_paths_and_sandboxed_workspace_risks_are_routine() {
    let stays: fl_lines::StaysInside = Arc::new(|risk| risk == "rm-recursive");
    let approval = |fields: Value| -> Approval {
        let mut approval = json!({ "id": "a", "tool": "bash", "target": "", "reason": "" });
        for (key, value) in fields.as_object().unwrap() {
            approval[key] = value.clone();
        }
        serde_json::from_value(approval).unwrap()
    };
    let outside = approval(json!({ "action": "external_path" }));
    let clean = approval(json!({ "action": "shell", "risks": [{ "id": "rm-recursive" }] }));
    let push = approval(json!({ "action": "shell", "risks": [{ "id": "git-push-force" }] }));
    let asked = approval(json!({ "action": "shell" }));
    let human = approval(json!({ "action": "external_path", "humanOnly": true }));
    let agent = Some("agent");
    assert!(!critical(Some(&outside), false, agent, &stays));
    assert!(!critical(Some(&clean), true, agent, &stays));
    assert!(critical(Some(&clean), false, agent, &stays));
    assert!(critical(Some(&push), true, agent, &stays));
    assert!(critical(Some(&asked), true, agent, &stays));
    assert!(critical(Some(&human), true, agent, &stays));
    assert!(critical(Some(&outside), true, Some("confirm"), &stays));
    assert!(critical(Some(&outside), true, None, &stays));
    assert!(critical(None, true, agent, &stays));
}

fn waiting(stage: &Stage, session: &str, approval: &Value) -> Value {
    json!({
        "kind": "task",
        "project": stage.project,
        "sessionId": session,
        "state": "waiting_approval",
        "pending": { "approval": approval },
        "source": stage.project,
        "body": "Needs a decision",
        "trust": "relay",
        "dedupeKey": approval["id"],
    })
}

fn approval(id: &str, target: &str, human_only: bool) -> Value {
    json!({
        "id": id,
        "callId": "call",
        "action": "external_path",
        "tool": "write",
        "target": target,
        "reason": "Outside the project",
        "humanOnly": human_only,
        "createdAt": time::now_ms(),
        "expiresAt": time::now_ms() + 60_000,
    })
}

type Values = Arc<Mutex<Vec<Value>>>;

/// Lets the project show the approvals that wait, and take the answers.
fn answering(stage: &Stage) -> (Values, Values) {
    let waits = Arc::new(Mutex::new(Vec::<Value>::new()));
    let answered = Arc::new(Mutex::new(Vec::new()));
    let (own_waits, own_answered) = (waits.clone(), answered.clone());
    stage.daemon.answers(move |command| {
        let reply = match command["type"].as_str() {
            Some("approval.respond") => {
                lock(&own_waits).retain(|approval| approval["id"] != command["id"]);
                lock(&own_answered).push(command);
                json!({ "ok": true })
            }
            _ => status(lock(&own_waits).clone()),
        };
        async move { reply }
    });
    (waits, answered)
}

async fn task(stage: &Stage) -> String {
    let line = stage.line();
    let args =
        json!({ "project": stage.project, "title": "Build", "brief": "Build", "sandbox": false });
    let args = Delegate::parse(args).unwrap();
    line.tasks
        .delegate(args, &line.signal, None)
        .await
        .unwrap()
        .session_id
}

fn approve(stage: &Stage, session: &str, id: &str) -> fl_ports::testing::Turn {
    let args = json!({
        "operation": "approve",
        "project": stage.project,
        "sessionId": session,
        "approvalId": id,
        "decision": "allow_once",
    });
    call(id, "tasks", args)
}

#[tokio::test]
async fn a_line_settles_a_routine_approval_and_leaves_a_human_only_one_to_the_person() {
    let stage = Stage::new(Vec::new()).await;
    let session = task(&stage).await;
    let (waits, answered) = answering(&stage);

    stage.model.push(approve(&stage, &session, "routine"));
    stage.model.push(text_turn(""));
    let routine = approval("routine", "/srv/data/routine", false);
    lock(&waits).push(routine.clone());
    stage
        .home
        .relay(waiting(&stage, &session, &routine))
        .await
        .unwrap();
    assert_eq!(lock(&answered).len(), 1);
    assert_eq!(lock(&answered)[0]["decision"], "allow_once");
    assert_eq!(stage.home.state().unwrap()["inbox"], json!([]));
    let noted = row(&stage.line(), |row| {
        row.entry.reason.contains("/srv/data/routine")
    });
    assert!(noted.is_some());

    stage.model.push(approve(&stage, &session, "human"));
    stage.model.push(text_turn(""));
    let human = approval("human", "/srv/data/human", true);
    lock(&waits).push(human.clone());
    stage
        .home
        .relay(waiting(&stage, &session, &human))
        .await
        .unwrap();
    assert_eq!(lock(&answered).len(), 1);
    let inbox = &stage.home.state().unwrap()["inbox"];
    assert_eq!(inbox[0]["kind"], "approval");
    assert_eq!(inbox[0]["requestId"], "human");
    assert_eq!(
        *lock(&stage.pushed),
        ["Lines: Waiting for your approval: Build (approval)"]
    );
    stage.end().await;
}

#[tokio::test]
async fn a_routine_approval_the_line_left_open_goes_to_the_person() {
    let stage = Stage::new(Vec::new()).await;
    let session = task(&stage).await;
    let (waits, _) = answering(&stage);
    stage.model.push(text_turn("I will look later."));
    let routine = approval("routine", "/srv/data", false);
    lock(&waits).push(routine.clone());
    stage
        .home
        .relay(waiting(&stage, &session, &routine))
        .await
        .unwrap();
    assert_eq!(
        stage.home.state().unwrap()["inbox"][0]["requestId"],
        "routine"
    );
    stage.end().await;
}

#[tokio::test]
async fn the_inbox_explains_a_request_and_takes_the_answer() {
    let stage = Stage::new(vec![text_turn("")]).await;
    let session = task(&stage).await;
    let (waits, answered) = answering(&stage);
    let asked = approval("a1", "/srv/data", true);
    lock(&waits).push(asked.clone());
    stage
        .home
        .relay(waiting(&stage, &session, &asked))
        .await
        .unwrap();
    let explained = json!({
        "kind": "task", "project": stage.project, "sessionId": session,
        "explained": { "callId": "call", "text": "Writes the report" },
        "source": stage.project, "body": "", "trust": "relay", "dedupeKey": "explained",
    });
    stage.home.relay(explained).await.unwrap();
    let item = stage.home.state().unwrap()["inbox"][0].clone();
    assert_eq!(item["id"], "approval:lines:a1");
    assert_eq!(item["task"], "Build");
    assert_eq!(item["explanation"], "Writes the report");

    let id = "approval:lines:a1".to_owned();
    let wrong = stage
        .home
        .respond(id.clone(), json!({ "answers": {} }))
        .await;
    assert_eq!(wrong.unwrap_err().message, "Invalid inbox response.");
    stage
        .home
        .respond(id, json!({ "approval": "allow_once" }))
        .await
        .unwrap();
    assert_eq!(lock(&answered)[0]["id"], "a1");
    assert_eq!(lock(&answered)[0]["sessionId"], session.as_str());
    assert_eq!(stage.home.state().unwrap()["inbox"], json!([]));
    let last = row(&stage.line(), |_| true).unwrap();
    assert_eq!(last.entry.act, Some(LinesAct::PersonAllowed));
    assert_eq!(last.entry.title.as_deref(), Some("Build"));
    assert_eq!(last.entry.project.as_deref(), Some(stage.project.as_str()));
    stage.end().await;
}
