//! What the engine is told about work that it passed to a project whose runtime is scripted here.

use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use fl_base::BoxFuture;
use fl_base::paths::add_project;
use fl_base::testing::temp_dir;
use fl_daemon_core::{
    DEFAULT_RING_LIMITS, Observe, RegistryOptions, Retention, RuntimeHandlers, RuntimeProcess,
    WorkspaceRegistry,
};
#[cfg(unix)]
use fl_ports::CommandInput;
use fl_proto_services::flamewake::FlamewakeDaemonAsk;
use serde_json::{Value, json};
use tokio::sync::mpsc;

#[cfg(unix)]
use super::engine::{Flamewake, FlamewakeOptions};
use super::pass::Pass;
use crate::lines::LinesObserver;

/// Answers a prompt that is a list of messages with these messages; `null` is the response.
struct Fake(Arc<dyn RuntimeHandlers>);

impl RuntimeProcess for Fake {
    fn pid(&self) -> u32 {
        1
    }

    fn send(&self, line: &str) {
        let command: Value = serde_json::from_str(line).expect("a command");
        let script = command["prompt"]
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok());
        let Some(Value::Array(script)) = script else {
            return;
        };
        assert_eq!(
            (&command["type"], &command["origin"]),
            (&json!("run"), &Value::Null)
        );
        for mut message in script {
            if message.is_null() {
                message =
                    json!({ "type": "response", "requestId": command["requestId"], "ok": true });
            } else {
                message["sessionId"] = command["sessionId"].clone();
            }
            self.0.line(&message.to_string());
        }
    }

    fn stop(&self) -> BoxFuture<'static, ()> {
        self.0.exit(Some(0), None);
        Box::pin(async {})
    }
}

fn registry(observe: Observe) -> Arc<WorkspaceRegistry> {
    Arc::new(WorkspaceRegistry::new(RegistryOptions {
        home: None,
        server: None,
        computers: None,
        epoch: "e".into(),
        retain: Retention::Always,
        spawn: Arc::new(|cwd, _, handlers| {
            handlers.line(&json!({ "type": "status", "cwd": cwd }).to_string());
            Ok(Arc::new(Fake(handlers)))
        }),
        daemon: None,
        observe: Some(observe),
        log: Arc::new(|_| {}),
        grace: Duration::from_secs(1),
        ring: DEFAULT_RING_LIMITS,
    }))
}

#[tokio::test]
async fn a_passed_task_is_accepted_and_then_told() {
    let folder = temp_dir();
    let project = folder.join("project");
    std::fs::create_dir(&project).expect("a folder");
    add_project(&folder, &project).expect("a project");
    let pass: Arc<OnceLock<Weak<Pass>>> = Arc::default();
    let observed = Arc::clone(&pass);
    let registry = registry(Arc::new(move |workspace, message| {
        if let Some(pass) = observed.get().and_then(Weak::upgrade) {
            pass.observe(workspace, message);
        }
    }));
    let (sent, mut asks) = mpsc::unbounded_channel();
    let send = Arc::new(move |ask: FlamewakeDaemonAsk| {
        let _ = sent.send(json!(ask));
    });
    let lines = Arc::new(LinesObserver::default());
    let runs = Pass::new(folder.to_path_buf(), Arc::clone(&registry), lines, send);
    let _ = pass.set(Arc::downgrade(&runs));
    runs.start();
    let mut next = async || {
        let ask = tokio::time::timeout(Duration::from_secs(10), asks.recv()).await;
        ask.expect("an ask in time").expect("an ask")
    };
    let known = json!({ "type": "flecten", "lines": [], "projects": ["project"] });
    assert_eq!(next().await, known);

    runs.accept("p".into(), "elsewhere".into(), "Read".into());
    let unknown = "No line or project has that name.";
    assert_eq!(
        next().await,
        json!({ "type": "passed", "id": "p", "ok": false, "text": unknown })
    );

    let said = |text: &str| json!({ "type": "message.finished", "text": text });
    let end = |reason: &str, summary: &str| {
        let result = json!({ "stopReason": reason, "summary": summary });
        json!({ "type": "session.finished", "result": result })
    };
    let asked = json!({ "type": "approval.requested", "approval": { "id": "a" } });
    let worker = |event: Value| json!({ "type": "worker.event", "event": event });
    let mut private = said("Only for the harness.");
    private["private"] = true.into();
    let failed = json!({ "type": "error", "code": "run_failed", "message": "No key." });
    let waits = "It waits for the user's answer in Flecten.";
    for (script, told) in [
        (
            json!([
                null,
                said("Looking."),
                said("All clear."),
                end("end", "Done")
            ]),
            vec!["All clear."],
        ),
        // It ends before its command is answered: the news still comes after the acceptance.
        (
            json!([said("At once."), end("done", ""), null]),
            vec!["At once."],
        ),
        (json!([null, private, end("done", "Done")]), vec!["Done"]),
        (
            json!([null, said("Half"), end("max_turns", "")]),
            vec!["max_turns"],
        ),
        (
            json!([null, asked, asked, worker(asked.clone()), failed]),
            vec![waits, "No key."],
        ),
    ] {
        runs.accept("p".into(), "project".into(), script.to_string());
        assert_eq!(
            next().await,
            json!({ "type": "passed", "id": "p", "ok": true, "text": "" })
        );
        for text in told {
            assert_eq!(
                next().await,
                json!({ "type": "told", "from": "project", "text": text })
            );
        }
    }
    runs.stop();
    registry.close_all(false).await;
}

/// An engine that has no model until somebody changes a setting.
#[cfg(unix)]
const ENGINE: &str = r#"#!/bin/sh
hello() {
  echo '{"type":"hello","system":"linux","version":"1","mics":[],"needs":["key"],"settings":{"key":'"$1"',"model":null,"lang":"en","usd_per_hour":2,"private":[],"terms":[],"talk_key":"F9","mic":null,"calm":false,"met":false}}'
}
while read -r line; do
  case "$line" in
    *'"ready"'*) hello false ;;
    *'"calm"'*) hello true ;;
    *'"quit"'*) exit 0 ;;
  esac
done
"#;

#[cfg(unix)]
#[tokio::test]
async fn it_starts_with_flecten_only_after_it_got_a_model() {
    use std::os::unix::fs::PermissionsExt;

    let folder = temp_dir();
    let binary = folder.join("engine");
    std::fs::write(&binary, ENGINE).expect("an engine");
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).expect("a mode");
    let engine = Flamewake::new(FlamewakeOptions {
        profile: folder.to_path_buf(),
        server: false,
        env: [("FLECTEN_FLAMEWAKE".into(), binary.into())].into(),
        log: Arc::new(|_| {}),
        registry: registry(Arc::new(|_, _| {})),
        lines: Arc::default(),
    });
    let ask = async |command: Value| {
        let command = CommandInput::parse(command).expect("a command");
        let reply = engine.command(&command, "r", None).expect("its command");
        assert_eq!(reply.await["ok"], true);
    };
    let saved = async |on: bool| {
        let expected = json!({ "enabled": on });
        for _ in 0..200 {
            let text = std::fs::read(folder.join("flamewake.json")).unwrap_or_default();
            if serde_json::from_slice::<Value>(&text).is_ok_and(|value| value == expected) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("enabled is not saved as {on}");
    };

    ask(json!({ "type": "flamewake.enable", "on": true })).await;
    saved(false).await;
    ask(
        json!({ "type": "flamewake.ask", "ask": { "type": "set", "name": "calm", "value": true } }),
    )
    .await;
    saved(true).await;
    ask(json!({ "type": "flamewake.enable", "on": false })).await;
    saved(false).await;
}
