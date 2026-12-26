//! A daemon whose runtimes are scripted and live in the test.

use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Result;
use fl_base::json::JsonObject;
use fl_daemon_core::{
    Capabilities, DEFAULT_RING_LIMITS, DaemonClient, DaemonHello, GatewayContext, Limits,
    LinesWorkspace, RegistryOptions, RequestGuard, Retention, RingLimits, SSE_HEARTBEAT, Server,
    WorkspaceContext, WorkspaceInfo, WorkspaceRegistry, WorkspaceState, create_token,
    fetch_handler, refused, serve,
};
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::time::sleep;

use crate::script::Script;

pub const EPOCH: &str = "0123456789abcdef";

pub fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        other => panic!("{other} is not an object"),
    }
}

pub struct Setup {
    pub retain: Retention,
    pub grace: Duration,
    pub ring: RingLimits,
    pub command_timeout: Duration,
    pub home: Option<String>,
    pub lines: Option<Arc<dyn LinesWorkspace>>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            retain: Retention::Always,
            grace: Duration::from_millis(150),
            ring: DEFAULT_RING_LIMITS,
            command_timeout: Duration::from_secs(10),
            home: None,
            lines: None,
        }
    }
}

pub struct Daemon {
    pub client: DaemonClient,
    pub registry: Arc<WorkspaceRegistry>,
    pub script: Arc<Script>,
    pub server: Server,
    pub token: String,
    pub shutdowns: Arc<AtomicU32>,
    pub observed: Arc<Mutex<Vec<Value>>>,
    pub logged: Arc<Mutex<Vec<String>>>,
}

pub fn registry_options(script: &Arc<Script>, setup: &Setup) -> RegistryOptions {
    RegistryOptions {
        home: setup.home.clone(),
        server: None,
        computers: None,
        epoch: EPOCH.to_owned(),
        retain: setup.retain,
        spawn: script.spawner(),
        daemon: None,
        observe: None,
        log: Arc::new(|_| {}),
        grace: setup.grace,
        ring: setup.ring,
    }
}

pub async fn daemon(setup: Setup) -> Daemon {
    daemon_with(setup, |_| {}).await
}

pub async fn daemon_with(setup: Setup, change: impl FnOnce(&mut RegistryOptions)) -> Daemon {
    let script = Arc::new(Script::default());
    let mut options = registry_options(&script, &setup);
    let observed: Arc<Mutex<Vec<Value>>> = Arc::default();
    let logged: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = Arc::clone(&observed);
    options.observe = Some(Arc::new(move |_, message| {
        seen.lock().unwrap().push(Value::Object(message.clone()));
    }));
    let lines = Arc::clone(&logged);
    options.log = Arc::new(move |line| lines.lock().unwrap().push(line.to_owned()));
    change(&mut options);
    let registry = Arc::new(WorkspaceRegistry::new(options));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let token = create_token();
    let restarting = Arc::clone(&registry);
    let shutdowns = Arc::new(AtomicU32::new(0));
    let (stopping, stopped) = (Arc::clone(&shutdowns), Arc::clone(&shutdowns));
    let retain = setup.retain;
    let context = GatewayContext {
        guard: RequestGuard::new(&token, listener.local_addr().unwrap().port()),
        workspaces: WorkspaceContext {
            registry: Arc::clone(&registry),
            epoch: EPOCH.to_owned(),
            command_timeout: setup.command_timeout,
            heartbeat: SSE_HEARTBEAT,
            lines: setup.lines,
        },
        flamewake: None,
        remote: None,
        server: None,
        computers: None,
        hello: Arc::new(move || hello(retain)),
        stopping: Arc::new(move || stopping.load(SeqCst) > 0),
        shutdown: Arc::new(move || {
            stopped.fetch_add(1, SeqCst);
        }),
        restart: Some(Arc::new(move || {
            let registry = Arc::clone(&restarting);
            Box::pin(async move {
                registry.prepare_restart().await?;
                registry.close_all(true).await;
                Ok(())
            })
        })),
    };
    let server = serve(listener, fetch_handler(context)).unwrap();
    let client = DaemonClient::new(&format!("http://{}", server.address()), &token);
    Daemon {
        client,
        registry,
        script,
        server,
        token,
        shutdowns,
        observed,
        logged,
    }
}

pub fn hello(retain: Retention) -> DaemonHello {
    DaemonHello {
        name: "flectend".to_owned(),
        version: "0.2.11".to_owned(),
        protocol_version: 1,
        epoch: EPOCH.to_owned(),
        pid: std::process::id(),
        started_at: "2026-12-25T10:00:00.000Z".to_owned(),
        owned: true,
        retain,
        capabilities: Capabilities {
            transports: ["http", "sse", "websocket"].map(str::to_owned).to_vec(),
            resume: true,
            remote: None,
            restart: Some(true),
        },
        limits: Limits {
            max_command_bytes: 4_194_304,
            replay_entries: 5_000,
            replay_chars: 16_777_216,
        },
    }
}

impl Daemon {
    /// Opens a new folder and waits until its runtime reported status.
    pub async fn running(&self, cwd: &str) -> WorkspaceInfo {
        let id = self.client.open(cwd, false).await.unwrap().id;
        self.state(&id, WorkspaceState::Running).await
    }

    pub async fn state(&self, id: &str, state: WorkspaceState) -> WorkspaceInfo {
        let info = || self.registry.get(id).unwrap().info();
        until(&format!("{id} is {}", state.as_str()), || {
            info().state == state
        })
        .await;
        info()
    }

    pub async fn send(&self, id: &str, command: Value) -> Result<Value> {
        self.client
            .send(id, object(command))
            .await
            .map(Value::Object)
    }

    pub fn exits(&self) -> usize {
        self.observed
            .lock()
            .unwrap()
            .iter()
            .filter(|seen| seen["type"] == "agent.exit")
            .count()
    }
}

/// Waits up to five seconds.
pub async fn until(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}

/// The status and the code of a refusal.
pub fn code<T>(result: Result<T>) -> (u16, String) {
    let error = result.err().expect("a refusal");
    let status = refused(&error)
        .map(|refused| refused.status)
        .or(error.status())
        .unwrap_or(0);
    (status, error.code.as_str().to_owned())
}
