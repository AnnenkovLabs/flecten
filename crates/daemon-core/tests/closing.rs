//! A workspace that ends while a client or a command is on its way to it, and odd open requests.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_daemon_core::{
    DEFAULT_RING_LIMITS, RESUME_GRACE, Retention, RingEntry, Workspace, WorkspaceOptions,
    WorkspaceSink,
};
use fl_ports::CommandInput;
use serde_json::json;

use crate::raw::ask;
use crate::script::Script;
use crate::support::{Setup, code, daemon};

type Slot = Arc<Mutex<Weak<Workspace>>>;

#[derive(Default)]
struct Sink(AtomicBool);

impl WorkspaceSink for Sink {
    fn deliver(&self, _: &RingEntry) {}

    fn close(&self, _: bool) {
        self.0.store(true, SeqCst);
    }
}

/// A workspace that is closed by whoever watches a run of Lines begin.
fn closing(script: &Arc<Script>) -> Arc<Workspace> {
    let slot: Slot = Arc::default();
    let watched = Arc::clone(&slot);
    let workspace = Workspace::new(WorkspaceOptions {
        id: "ws_test".to_owned(),
        cwd: "/project".to_owned(),
        projectless: false,
        epoch: "e".to_owned(),
        retain: Retention::Always,
        lines: false,
        location: None,
        spawn: script.spawner(),
        daemon: None,
        observe: Some(Arc::new(move |_, message| {
            if message["type"] == "run"
                && let Some(workspace) = watched.lock().unwrap().upgrade()
            {
                tokio::spawn(workspace.close(false));
                while !workspace.info().state.as_str().eq("stopped") {
                    std::thread::yield_now();
                }
            }
        })),
        cursors: Arc::default(),
        ring: DEFAULT_RING_LIMITS,
        grace: RESUME_GRACE,
        log: Arc::new(|_| {}),
    });
    *slot.lock().unwrap() = Arc::downgrade(&workspace);
    workspace
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closed_workspace_starts_no_runtime_and_keeps_no_client() {
    let script = Arc::new(Script::default());
    let workspace = closing(&script);
    let command = json!({ "type": "run", "origin": "lines", "sessionId": "s" });
    let command = CommandInput::parse(command).unwrap();
    let answer = workspace
        .request(command, Duration::from_secs(5), None)
        .await;
    assert_eq!(code(answer), (409, "command_refused".into()));
    assert_eq!(script.starts(), 0);

    let sink = Arc::new(Sink::default());
    let late = workspace.attach("a", true, None, Arc::clone(&sink) as Arc<dyn WorkspaceSink>);
    assert!(sink.0.load(SeqCst));
    drop(late);
}

#[tokio::test]
async fn an_open_request_may_start_with_a_byte_order_mark_but_names_no_null() {
    let daemon = daemon(Setup::default()).await;
    let folder = temp_dir();
    let bearer = format!("Bearer {}", daemon.token);
    let headers = [
        ("authorization", bearer.as_str()),
        ("content-type", "application/json"),
    ];
    let open = async |body: String| ask(&daemon, "POST /v1/workspaces", &headers, &body).await;
    let marked = format!("\u{feff}{}", json!({ "cwd": folder.to_str() }));
    assert_eq!(open(marked).await.status, 200);
    for field in ["projectless", "location"] {
        let mut body = json!({ "cwd": folder.to_str() });
        body[field] = json!(null);
        assert_eq!(open(body.to_string()).await.status, 422, "{field}");
    }
}
