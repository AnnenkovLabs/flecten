//! The reviews of a project: one at a time, kept, sorted by the person and suggested.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fl_base::{Abort, BoxFuture};
use fl_events::Event;
use fl_ports::SubagentChildRequest;
use serde_json::{Value, json};

use crate::support::{
    Logs, PAY, covered, finding, has, input, now, plain, prompt, review, service, settled,
};

#[tokio::test]
async fn one_review_runs_at_a_time_and_a_stopped_or_lost_one_is_kept() {
    let dir = plain(&[("src/pay.ts", PAY)]);
    let gate = Abort::new();
    let open = gate.clone();
    let answer = move |_: SubagentChildRequest| -> BoxFuture<'static, Value> {
        let open = open.clone();
        Box::pin(async move {
            open.cancelled().await;
            covered(json!([finding(75)]))
        })
    };
    let (first, calls) = service(&dir, Logs::default(), answer.clone());
    let project = || input(json!({ "kind": "project" }), "single");
    let id = first.start(project()).await.unwrap().run.unwrap().id;
    let busy = first.start(project()).await.err().unwrap();
    assert!(busy.message.contains("already running"), "{busy}");
    let asked = async {
        while calls.ids().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), asked)
        .await
        .unwrap();
    let active = async || {
        first
            .overview()
            .await
            .unwrap()
            .overview
            .unwrap()
            .active_run_id
    };
    assert_eq!(active().await.as_deref(), Some(id.as_str()));
    let (stopped, ()) = tokio::join!(first.stop(&id), async { gate.cancel() });
    let run = json!(stopped.unwrap().run.unwrap());
    assert_eq!(
        (&run["status"], &run["incomplete"]),
        (&json!("stopped"), &json!(true))
    );
    assert_eq!(run["jobs"][0]["status"], "stopped");
    assert!(
        run["notes"]
            .as_array()
            .unwrap()
            .contains(&json!({ "code": "interrupted" }))
    );
    assert_eq!(active().await, None);

    // The process ended while a run was going on.
    let folder = dir.join(".flecten/reviews");
    let mut files = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    let file = files
        .find(|path| path.to_string_lossy().contains(&id))
        .unwrap();
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace(&id, "rv_stale");
    let mut stale: Value = serde_json::from_str(&text).unwrap();
    (stale["status"], stale["notes"]) = (json!("running"), json!([]));
    let name = file.to_string_lossy().replace(&id, "rv_stale");
    std::fs::write(name, stale.to_string()).unwrap();
    let (again, _) = service(&dir, Logs::default(), answer);
    let runs = again.list().await.unwrap().runs.unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|run| json!(run.status) == "stopped"));
    let run = json!(again.get("rv_stale").await.unwrap().run.unwrap());
    assert!(
        run["notes"]
            .as_array()
            .unwrap()
            .contains(&json!({ "code": "interrupted" }))
    );
    let missing = again.get("rv_missing").await.err().unwrap();
    assert!(missing.message.contains("was not found"), "{missing}");
}

#[tokio::test]
async fn what_the_person_meant_is_remembered_until_it_is_opened_again() {
    let dir = plain(&[("src/pay.ts", PAY)]);
    let (service, calls) = service(&dir, Logs::default(), |_| {
        now(covered(json!([finding(100)])))
    });
    let project = || input(json!({ "kind": "project" }), "single");
    let first = review(&service, project()).await;
    assert_eq!(first.score, Some(85.0));
    let triage = async |to: &str| {
        let ids = [&first.findings[0].id];
        let input = json!({ "id": first.id, "findingIds": ids, "triage": to });
        json!(
            service
                .triage(serde_json::from_value(input).unwrap())
                .await
                .unwrap()
        )
    };
    let handoff = triage("fixing").await["handoff"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(handoff.contains("# Fix selected review findings"));
    assert!(handoff.contains("- location: src/pay.ts:2-2"), "{handoff}");
    let intended = triage("intended").await;
    assert_eq!(intended.get("handoff"), None);
    assert_eq!(
        (
            intended["run"]["score"].as_f64(),
            &intended["run"]["verdict"]
        ),
        (Some(100.0), &json!("clean"))
    );

    let second = json!(review(&service, project()).await);
    assert_eq!(
        (&second["round"], &second["findings"]),
        (&json!(2), &json!([]))
    );
    has(&second, "dropped", "1");
    let told = &calls.all()[1].system_prompt;
    assert!(told.contains("- src/pay.ts: Division by zero in charge"));

    assert_eq!(triage("open").await["run"]["score"].as_f64(), Some(85.0));
    assert_eq!(review(&service, project()).await.findings.len(), 1);
    assert_eq!(
        service.delete(&first.id).await.unwrap().runs.unwrap().len(),
        2
    );
}

#[tokio::test]
async fn suggestions_name_only_what_exists() {
    let dir = plain(&[("src/auth/login.ts", "export const login = 1;\n")]);
    let logs = || {
        let event = |value: Value| Event::parse(value).unwrap();
        Logs(vec![
            event(
                json!({ "type": "session.started", "sessionId": "s1", "provider": "p", "model": "m", "prompt": "Add login" }),
            ),
            event(json!({
                "type": "tool.finished", "sessionId": "s1", "result": { "ok": true, "output": "" },
                "call": { "id": "c1", "name": "write", "args": { "path": "src/auth/login.ts", "content": "" } },
            })),
        ])
    };
    let failing = Arc::new(AtomicBool::new(false));
    let fails = failing.clone();
    let answer = move |_: SubagentChildRequest| {
        now(if fails.load(Ordering::SeqCst) {
            json!("rate limited")
        } else {
            json!({
                "areas": [
                    { "title": "Authentication", "paths": ["src/auth/"], "reason": "Recent churn." },
                    { "title": "Invented", "paths": ["src/nowhere/**"], "reason": "Does not exist." },
                ],
                "lenses": [
                    { "title": "Security", "instructions": "A built-in lens under its own name." },
                    { "title": "Money math", "instructions": "Trace every amount to its rounding." },
                ],
                "sessions": [
                    { "sessionId": "s1", "title": "Login flow", "verify": "Check the logout path." },
                    { "sessionId": "ghost", "title": "Unknown", "verify": "Nothing." },
                ],
            })
        })
    };
    let suggested = async |service: &fl_review::ReviewService| loop {
        let now = service
            .overview()
            .await
            .unwrap()
            .suggestions
            .map(|found| json!(found));
        match now {
            Some(found) if found["status"] != "running" => return found,
            _ => tokio::time::sleep(Duration::from_millis(5)).await,
        }
    };
    let (first, calls) = service(&dir, logs(), answer.clone());
    let ask = |input: Value| serde_json::from_value(input).unwrap();
    let started = first
        .suggest(ask(json!({ "language": "ru" })))
        .await
        .unwrap();
    assert_eq!(json!(started.suggestions.unwrap())["status"], "running");
    let ready = suggested(&first).await;
    assert_eq!(ready["status"], "ready");
    assert_eq!(
        ready["areas"],
        json!([{ "title": "Authentication", "paths": ["src/auth"], "reason": "Recent churn.", "files": 1 }])
    );
    assert_eq!(
        ready["lenses"],
        json!([{ "title": "Money math", "instructions": "Trace every amount to its rounding." }])
    );
    assert_eq!(
        ready["sessions"],
        json!([{ "sessionId": "s1", "title": "Login flow", "files": 1, "verify": "Check the logout path." }])
    );
    assert!(
        calls.all()[0]
            .system_prompt
            .contains("Interface language: Russian.")
    );
    assert!(prompt(&calls.all()[0]).contains("request: Add login"));

    let (again, _) = service(&dir, logs(), answer);
    assert_eq!(suggested(&again).await["status"], "ready");
    again.suggest(ask(json!({}))).await.unwrap();
    let kept = json!(again.unsuggest().await.unwrap().suggestions.unwrap());
    assert_eq!(kept["status"], "ready");
    assert!(!again.busy());
    failing.store(true, Ordering::SeqCst);
    again.suggest(ask(json!({}))).await.unwrap();
    let failed = suggested(&again).await;
    assert_eq!(
        (&failed["status"], &failed["error"]),
        (&json!("failed"), &json!("rate limited"))
    );
    assert_eq!(failed["areas"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_window_starts_reads_and_deletes_a_review() {
    let dir = plain(&[("src/pay.ts", PAY)]);
    let (service, _) = service(&dir, Logs::default(), |_| {
        now(covered(json!([finding(75)])))
    });
    let table = fl_review::commands(service.clone());
    let call = async |command: Value| {
        let input = fl_ports::CommandInput::parse(command).unwrap();
        table.call(input).await.unwrap().unwrap()["review"].clone()
    };
    let overview = call(json!({ "type": "review.overview" })).await;
    assert_eq!(overview["overview"]["projectFiles"], 1);
    let lenses = json!([{ "kind": "builtin", "id": "correctness" }]);
    let start = json!({ "type": "review.start", "target": { "kind": "project" }, "lenses": lenses, "mode": "single" });
    let id = call(start).await["run"]["id"].as_str().unwrap().to_owned();
    settled(&service, &id).await;
    let run = call(json!({ "type": "review.get", "id": id })).await["run"].clone();
    assert_eq!(run["status"], "done");
    let ids = [&run["findings"][0]["id"]];
    let triage =
        json!({ "type": "review.triage", "id": id, "findingIds": ids, "triage": "fixing" });
    assert!(
        call(triage).await["handoff"]
            .as_str()
            .unwrap()
            .contains("Division by zero")
    );
    assert_eq!(
        call(json!({ "type": "review.list" })).await["runs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        call(json!({ "type": "review.delete", "id": id })).await["runs"],
        json!([])
    );
}
