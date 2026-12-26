//! A remote control with scripted runtimes, listening on a free port.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::json::{self, JsonObject};
use fl_computers::{Presence, PresenceOptions};
use fl_daemon_core::{
    Capabilities, DEFAULT_RING_LIMITS, DaemonHello, Limits, RegistryOptions, Retention,
    RuntimeHandlers, RuntimeProcess, RuntimeSpawner, SSE_HEARTBEAT, WorkspaceContext,
    WorkspaceRegistry,
};
use serde_json::{Value, json};

use crate::control::{RemoteControl, RemoteOptions};
use crate::server::hub::HubHooks;

pub const EPOCH: &str = "0123456789abcdef";

/// Answers every command with `ok` and remembers it.
struct Echo {
    handlers: Arc<dyn RuntimeHandlers>,
    commands: Arc<Mutex<Vec<Value>>>,
}

impl RuntimeProcess for Echo {
    fn pid(&self) -> u32 {
        1
    }

    fn send(&self, line: &str) {
        let command = json::parse(line).unwrap();
        self.commands.lock().unwrap().push(command.clone());
        let reply = json!({
            "type": "response", "requestId": command["requestId"], "ok": true,
            "echo": command["type"],
        });
        let handlers = Arc::clone(&self.handlers);
        tokio::spawn(async move { handlers.line(&reply.to_string()) });
    }

    fn stop(&self) -> fl_base::BoxFuture<'static, ()> {
        self.handlers.exit(Some(0), None);
        Box::pin(async {})
    }
}

pub fn registry(commands: &Arc<Mutex<Vec<Value>>>) -> Arc<WorkspaceRegistry> {
    let commands = Arc::clone(commands);
    let spawn: RuntimeSpawner = Arc::new(move |_, _, handlers| {
        Ok(Arc::new(Echo {
            handlers,
            commands: Arc::clone(&commands),
        }) as Arc<dyn RuntimeProcess>)
    });
    Arc::new(WorkspaceRegistry::new(RegistryOptions {
        home: None,
        server: None,
        computers: None,
        epoch: EPOCH.to_owned(),
        retain: Retention::Always,
        spawn,
        daemon: None,
        observe: None,
        log: Arc::new(|_| {}),
        grace: Duration::from_millis(100),
        ring: DEFAULT_RING_LIMITS,
    }))
}

pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn hello() -> DaemonHello {
    DaemonHello {
        name: "flectend".into(),
        version: "0.2.11".into(),
        protocol_version: 1,
        epoch: EPOCH.into(),
        pid: 1,
        started_at: "2026-12-25T10:00:00.000Z".into(),
        owned: false,
        retain: Retention::Always,
        capabilities: Capabilities {
            transports: vec!["http".into()],
            resume: true,
            remote: Some(true),
            restart: None,
        },
        limits: Limits {
            max_command_bytes: 4_194_304,
            replay_entries: 5_000,
            replay_chars: 16_777_216,
        },
    }
}

pub struct Remote {
    pub control: Arc<RemoteControl>,
    pub url: String,
}

pub async fn remote(profile: &Path, server: bool) -> Remote {
    remote_at(profile, server, free_port(), Vec::new()).await
}

/// One that tells `addresses` as its own.
pub async fn remote_at(profile: &Path, server: bool, port: u16, addresses: Vec<String>) -> Remote {
    std::fs::create_dir_all(profile.join("remote")).unwrap();
    let config = json!({ "enabled": true, "port": port, "keepAwake": false });
    std::fs::write(profile.join("remote/config.json"), config.to_string()).unwrap();
    let commands: Arc<Mutex<Vec<Value>>> = Arc::default();
    let registry = registry(&commands);
    let presence = Presence::new(PresenceOptions {
        projects: Arc::new(|| Box::pin(async { Ok(Vec::new()) })),
        version: "0.2.11".into(),
        epoch: EPOCH.into(),
        addresses: Arc::new(move || addresses.clone()),
        models: Arc::new(|| Box::pin(async { None })),
    });
    let hooks = server.then(|| HubHooks {
        registry: Arc::clone(&registry),
        home: Arc::new(|| None),
        observe: Arc::new(|_: &str, _: &str, _: &JsonObject| {}),
        activity: Arc::new(|| {}),
        online: Arc::new(|_: &str, _: bool| {}),
        execute: Arc::new(|command| Box::pin(async move { Ok(command["type"].clone()) })),
        command_timeout: Duration::from_secs(5),
    });
    let control = RemoteControl::new(RemoteOptions {
        context: WorkspaceContext {
            registry: Arc::clone(&registry),
            epoch: EPOCH.into(),
            command_timeout: Duration::from_secs(5),
            heartbeat: SSE_HEARTBEAT,
            lines: None,
        },
        hello: Arc::new(hello),
        stopping: Arc::new(|| false),
        activity: Arc::new(|_| {}),
        profile: profile.to_owned(),
        presence,
        computers: Arc::new(|| None),
        ui_dir: Some(profile.join("ui")),
        handoff: Arc::new(|_| {}),
        server: hooks,
        github: None,
    })
    .unwrap();
    control.start().await.unwrap();
    Remote {
        control,
        url: format!("http://127.0.0.1:{port}"),
    }
}

impl Remote {
    /// Asks `/v1/remote/pairings` and gives the code.
    pub async fn code(&self) -> String {
        let request = axum::extract::Request::builder()
            .method("POST")
            .uri("/v1/remote/pairings")
            .body(axum::body::Body::empty())
            .unwrap();
        let parts = ["v1", "remote", "pairings"].map(str::to_owned);
        let response = self.control.handle(request, &parts).await.unwrap();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let pairing: Value = serde_json::from_slice(&body).unwrap();
        pairing["code"].as_str().unwrap().to_owned()
    }
}

/// Waits up to five seconds.
pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting until {what}");
}
