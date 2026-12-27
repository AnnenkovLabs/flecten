//! A review service whose agents are answered by a test.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::{TempDir, temp_dir};
use fl_base::{BoxFuture, Error, Result};
use fl_events::event::TitleSource;
use fl_events::storage::{EventEnvelope, ForkSessionOptions, SessionListOptions, SessionSummary};
use fl_events::subagent::{SubagentChildResult, SubagentUsage};
use fl_events::{Event, EventKind};
use fl_ports::{DeletedSession, SessionLogs, SubagentChildRequest, TimedEvent};
use fl_proto_services::review::ReviewStartInput;
use fl_proto_services::review_run::{ReviewRun, ReviewRunStatus};
use fl_review::{ReviewConfig, ReviewDeps, ReviewService};
use serde_json::{Value, json};

/// The chats of a project: one with these events, or none.
#[derive(Default)]
pub struct Logs(pub Vec<Event>);

fn none<T: Send + 'static>() -> BoxFuture<'static, Result<T>> {
    Box::pin(async { Err(Error::invalid("no sessions")) })
}

impl SessionLogs for Logs {
    fn persist(&self, _: Event) -> BoxFuture<'_, Result<()>> {
        none()
    }
    fn envelopes<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<EventEnvelope>>> {
        none()
    }
    fn read<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<TimedEvent>>> {
        let timed = |event: &Event| TimedEvent {
            event: event.clone(),
            timestamp: None,
        };
        let events = self.0.iter().map(timed).collect();
        Box::pin(async { Ok(events) })
    }
    fn list(&self, _: SessionListOptions) -> BoxFuture<'_, Result<Vec<SessionSummary>>> {
        let at = "2026-01-01T00:00:00.000Z";
        let one = json!({ "id": "s1", "title": "Login", "project": "p", "createdAt": at, "updatedAt": at,
            "messageCount": 1, "lastPrompt": "Add login" });
        let list = (!self.0.is_empty()).then(|| serde_json::from_value(one).unwrap());
        Box::pin(async { Ok(list.into_iter().collect()) })
    }
    fn rename<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: TitleSource,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        none()
    }
    fn delete<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<DeletedSession>> {
        none()
    }
    fn fork<'a>(
        &'a self,
        _: &'a str,
        _: ForkSessionOptions,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        none()
    }
    fn indexed(&self) -> BoxFuture<'_, Result<()>> {
        none()
    }
    fn close<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
        none()
    }
}

/// The event of an agent reading a file.
pub fn opened(path: &str) -> EventKind {
    let event = json!({
        "type": "tool.finished", "sessionId": "child", "result": { "ok": true, "output": "" },
        "call": { "id": "c1", "name": "read", "args": { "path": path } },
    });
    Event::parse(event).unwrap().kind
}

pub fn git(cwd: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(status.status.success(), "{args:?}");
}

pub async fn settled(service: &ReviewService, id: &str) -> ReviewRun {
    for _ in 0..500 {
        let run = service.get(id).await.unwrap().run.unwrap();
        if run.status != ReviewRunStatus::Running && !service.busy() {
            return run;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not end");
}

/// Writes files of a project.
pub fn put(cwd: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = cwd.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// A project without a repository. The temporary folders of the build are inside one.
pub fn plain(files: &[(&str, &str)]) -> TempDir {
    let dir = temp_dir();
    put(&dir, &[(".git", "gitdir: nowhere\n")]);
    put(&dir, files);
    dir
}

/// What the agents of a review were asked.
#[derive(Clone, Default)]
pub struct Calls(pub Arc<Mutex<Vec<SubagentChildRequest>>>);

impl Calls {
    pub fn all(&self) -> Vec<SubagentChildRequest> {
        self.0.lock().unwrap().clone()
    }

    pub fn ids(&self) -> Vec<String> {
        self.all().iter().map(|call| call.spec.id.clone()).collect()
    }
}

pub fn prompt(request: &SubagentChildRequest) -> String {
    match &request.messages[0] {
        fl_events::Message::User(message) => message.content.clone(),
        _ => String::new(),
    }
}

/// Every agent costs 10 tokens in and 5 out. An answer that is a text is the error of the agent.
pub fn service(
    cwd: &Path,
    logs: Logs,
    answer: impl Fn(SubagentChildRequest) -> BoxFuture<'static, Value> + Send + Sync + 'static,
) -> (ReviewService, Calls) {
    let calls = Calls::default();
    let seen = calls.clone();
    let service = ReviewService::new(ReviewDeps {
        cwd: cwd.to_path_buf(),
        config: Arc::new(|| ReviewConfig {
            provider: "openai".to_owned(),
            model: "gpt-5".to_owned(),
            max_concurrent: 2,
        }),
        run_child: Arc::new(move |request| {
            seen.0.lock().unwrap().push(request.clone());
            let watcher = request.on_event.clone();
            let answer = answer(request);
            Box::pin(async move {
                let answer = answer.await;
                // An agent opens what it says it read.
                let claimed = answer["reviewed"].as_array().into_iter().flatten();
                for path in claimed.filter_map(Value::as_str) {
                    if let Some(watcher) = &watcher {
                        watcher(opened(path));
                    }
                }
                if let Some(error) = answer.as_str() {
                    return Err(Error::internal(error));
                }
                Ok(SubagentChildResult {
                    text: answer.to_string(),
                    usage: SubagentUsage {
                        input: 10.0,
                        output: 5.0,
                        ..SubagentUsage::default()
                    },
                    ..SubagentChildResult::default()
                })
            })
        }),
        sessions: Arc::new(logs),
    });
    (service, calls)
}

pub fn input(target: Value, mode: &str) -> ReviewStartInput {
    let lenses = json!([{ "kind": "builtin", "id": "correctness" }]);
    serde_json::from_value(json!({ "target": target, "lenses": lenses, "mode": mode })).unwrap()
}

pub async fn review(service: &ReviewService, input: ReviewStartInput) -> ReviewRun {
    let started = service.start(input).await.unwrap().run.unwrap();
    settled(service, &started.id).await
}

pub const PAY: &str = "export function charge(amount: number) {\n  return amount / 0;\n}\n";
pub const UTIL: &str = "export function id(value: string) {\n  return value;\n}\n";

pub fn finding(confidence: u8) -> Value {
    json!({
        "title": "Division by zero in charge", "severity": "high", "confidence": confidence,
        "file": "src/pay.ts", "startLine": 2, "evidence": "  return amount / 0;",
        "body": "The charge function divides the amount by zero on every call and returns Infinity.",
    })
}

pub fn covered(findings: Value) -> Value {
    json!({ "findings": findings, "reviewed": ["src/pay.ts", "./src/util.ts"], "skipped": [] })
}

pub fn now(value: Value) -> BoxFuture<'static, Value> {
    Box::pin(async { value })
}

pub fn has(value: &Value, code: &str, detail: &str) {
    let note = json!({ "code": code, "detail": detail });
    assert!(
        value["notes"].as_array().unwrap().contains(&note),
        "{}",
        value["notes"]
    );
}
