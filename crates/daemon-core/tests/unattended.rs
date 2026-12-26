//! A workspace without a daemon around it.

use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Error;
use fl_daemon_core::{
    RESUME_GRACE, Retention, RingEntry, Workspace, WorkspaceOptions, WorkspaceSink, WorkspaceState,
};
use fl_ports::CommandInput;
use serde_json::{Value, json};

use crate::script::Script;
use crate::support::{object, until};

#[derive(Default)]
struct Seen(Mutex<Vec<Value>>);

impl WorkspaceSink for Seen {
    fn deliver(&self, entry: &RingEntry) {
        self.0
            .lock()
            .unwrap()
            .push(serde_json::from_str(&entry.line).unwrap());
    }

    fn close(&self, _: bool) {}
}

fn options(script: &Arc<Script>, retain: Retention, seen: &Arc<Seen>) -> WorkspaceOptions {
    let observed = Arc::clone(seen);
    WorkspaceOptions {
        id: "ws_test".to_owned(),
        cwd: "/project".to_owned(),
        projectless: false,
        epoch: "e".to_owned(),
        retain,
        lines: false,
        location: None,
        spawn: script.spawner(),
        daemon: None,
        observe: Some(Arc::new(move |_, message| {
            observed
                .0
                .lock()
                .unwrap()
                .push(Value::Object(message.clone()));
        })),
        cursors: Arc::default(),
        ring: fl_daemon_core::DEFAULT_RING_LIMITS,
        grace: RESUME_GRACE,
        log: Arc::new(|_| {}),
    }
}

#[tokio::test(start_paused = true)]
async fn an_unattended_runtime_comes_back_until_it_keeps_dying() {
    let script = Arc::new(Script::default());
    script.crash.store(true, SeqCst);
    let seen = Arc::new(Seen::default());
    let workspace = Workspace::new(options(&script, Retention::Always, &seen));
    workspace.open();
    // The attempts take 30 s together.
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(script.starts(), 6);
    let kinds: Vec<_> = seen
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|one| one["type"].clone())
        .collect();
    assert_eq!(kinds.iter().filter(|kind| *kind == "agent.exit").count(), 6);
    assert_eq!(kinds.last().unwrap(), "runtime.exhausted");

    script.crash.store(false, SeqCst);
    let command = CommandInput::parse(json!({ "type": "status" })).unwrap();
    assert!(
        workspace
            .request(command, Duration::from_secs(5), None)
            .await
            .is_ok()
    );
    assert_eq!(workspace.info().state, WorkspaceState::Running);
}

#[tokio::test]
async fn a_runtime_that_cannot_be_started_answers_the_command_that_wanted_it() {
    let script = Arc::new(Script::default());
    let seen = Arc::new(Seen::default());
    let mut options = options(&script, Retention::Clients, &seen);
    options.spawn = Arc::new(|_, _, _| Err(Error::internal("no such program")));
    let workspace = Workspace::new(options);
    let sink = Arc::new(Seen::default());
    let attached = workspace.attach(
        "client-a",
        true,
        None,
        Arc::clone(&sink) as Arc<dyn WorkspaceSink>,
    );
    let command = CommandInput::parse(json!({ "type": "status", "requestId": "r" })).unwrap();
    workspace.command(command, "client-a", Some(attached.stream()));
    let got = sink.0.lock().unwrap().clone();
    assert_eq!(
        got,
        [
            json!({
                "type": "response", "requestId": "r", "ok": false,
                "error": "agent exited before completing the request",
            }),
            json!({ "type": "agent.exit", "code": null, "message": "no such program" }),
        ]
    );
    assert_eq!(workspace.info().state, WorkspaceState::Stopped);
}

#[tokio::test]
async fn an_exit_from_inside_the_start_or_the_stop_is_the_end_of_that_runtime() {
    struct Gone(Arc<dyn fl_daemon_core::RuntimeHandlers>);
    impl fl_daemon_core::RuntimeProcess for Gone {
        fn pid(&self) -> u32 {
            7
        }
        fn send(&self, _: &str) {}
        fn stop(&self) -> fl_base::BoxFuture<'static, ()> {
            self.0.exit(Some(0), None);
            Box::pin(std::future::ready(()))
        }
    }
    let script = Arc::new(Script::default());
    let seen = Arc::new(Seen::default());
    let mut options = options(&script, Retention::Clients, &seen);
    let at_once = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let ends = Arc::clone(&at_once);
    options.spawn = Arc::new(move |_, _, handlers| {
        if ends.load(SeqCst) {
            handlers.exit(Some(9), None);
        }
        Ok(Arc::new(Gone(handlers)))
    });
    let workspace = Workspace::new(options);
    workspace.open();
    assert_eq!(
        (workspace.info().state, workspace.info().cursor),
        (WorkspaceState::Stopped, 1)
    );
    at_once.store(false, SeqCst);
    workspace.open();
    assert_eq!(workspace.info().pid, Some(7));
    workspace.close(false).await;
    // The daemon asked for this one, so nobody hears of a crash.
    assert_eq!(
        (workspace.info().state, workspace.info().cursor),
        (WorkspaceState::Stopped, 1)
    );
}

#[tokio::test]
async fn the_daemon_answers_its_own_commands_and_sees_the_runs_of_lines() {
    let script = Arc::new(Script::default());
    let seen = Arc::new(Seen::default());
    let mut options = options(&script, Retention::Clients, &seen);
    options.daemon = Some(Arc::new(|command, id, stream, _| {
        let known = stream.is_some_and(|stream| stream.is_local());
        let answer = json!({ "type": "response", "requestId": id, "ok": true, "stream": known });
        (command.kind() == "flamewake.state")
            .then(|| Box::pin(std::future::ready(object(answer))) as fl_base::BoxFuture<'static, _>)
    }));
    let workspace = Workspace::new(options);
    let sink = Arc::new(Seen::default());
    let attached = workspace.attach(
        "client-a",
        true,
        None,
        Arc::clone(&sink) as Arc<dyn WorkspaceSink>,
    );
    let command = |value| CommandInput::parse(value).unwrap();
    let limit = Duration::from_secs(5);
    let own = || command(json!({ "type": "flamewake.state", "requestId": "f" }));
    let line = workspace
        .request(own(), limit, Some("client-a"))
        .await
        .unwrap();
    assert_eq!(
        line,
        r#"{"type":"response","requestId":"f","ok":true,"stream":true}"#
    );
    assert!(
        workspace
            .request(own(), limit, None)
            .await
            .unwrap()
            .ends_with(r#""stream":false}"#)
    );
    workspace.command(own(), "client-a", Some(attached.stream()));
    until("the reply", || !sink.0.lock().unwrap().is_empty()).await;
    assert_eq!(script.starts(), 0);

    let stream = Arc::clone(attached.stream());
    let told = Arc::new(Mutex::new(Vec::new()));
    let tell = |word: &'static str| {
        let told = Arc::clone(&told);
        Box::new(move || told.lock().unwrap().push(word))
    };
    stream.on_detach(tell("replaced"));
    stream.on_detach(tell("detached"));
    attached.detach(false);
    assert!(!stream.is_local());
    stream.on_detach(tell("late"));
    assert_eq!(*told.lock().unwrap(), ["detached", "late"]);

    let run = command(json!({ "type": "run", "origin": "lines", "requestId": "l" }));
    workspace.request(run, limit, None).await.unwrap();
    assert_eq!(
        seen.0.lock().unwrap()[0],
        json!({ "type": "run", "origin": "lines", "requestId": "l" })
    );
}
