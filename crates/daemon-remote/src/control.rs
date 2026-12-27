//! Remote control as a whole: its settings, the listener, the routes and `/v1/remote`.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use axum::extract::Request;
use axum::response::Response;
use fl_base::{Abort, Result, task};
use fl_computers::{Computers, Presence, Prover};
use fl_daemon_core::{
    DaemonHello, ProblemCode, Server, Workspace, WorkspaceContext, allow, json, not_found, refuse,
    serve,
};
use fl_proto_services::remote::{
    CloudflareMode, CloudflarePatch, RemotePushKind, RemotePushPayload, RemoteSettingsPatch,
    RemoteState,
};
use serde::Deserialize;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use crate::awake::keep_awake;
use crate::background::{background, is_app_image};
use crate::devices::Devices;
use crate::events::Streams;
use crate::github::GitHubHook;
use crate::http::{parse_body, parse_record};
use crate::listener::Listener;
use crate::notifications::Notifications;
use crate::routes::Routes;
use crate::server::hub::{HubHooks, LinkHub};
use crate::storage::{Config, Storage};

/// What remote control gets from the daemon.
pub struct RemoteOptions {
    /// Its `lines` is not used: a paired device sends no Lines commands to the daemon.
    pub context: WorkspaceContext,
    pub hello: Arc<dyn Fn() -> DaemonHello + Send + Sync>,
    pub stopping: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The person was active on a `phone`, a `browser` or the `desktop`.
    pub activity: Arc<dyn Fn(&'static str) + Send + Sync>,
    pub profile: PathBuf,
    pub presence: Arc<Presence>,
    /// Gives nothing in server mode and before the computers are made.
    pub computers: Arc<dyn Fn() -> Option<Arc<Computers>> + Send + Sync>,
    pub ui_dir: Option<PathBuf>,
    /// The daemon hands over to the system service, or back.
    pub handoff: Arc<dyn Fn(bool) + Send + Sync>,
    /// Server mode: the listener is always on, has no tunnels, and accepts computer links.
    pub server: Option<HubHooks>,
    /// Server mode: GitHub webhooks.
    pub github: Option<Arc<dyn GitHubHook>>,
}

/// The running listener and what holds the computer awake beside it.
#[derive(Default)]
struct Running {
    server: Option<Server>,
    awake: Abort,
}

/// Remote control of this daemon. Must be created inside a tokio runtime.
pub struct RemoteControl {
    options: RemoteOptions,
    storage: Arc<Storage>,
    devices: Arc<Devices>,
    routes: Arc<Routes>,
    streams: Arc<Streams>,
    notifications: Arc<Notifications>,
    hub: Option<Arc<LinkHub>>,
    changes: Mutex<Running>,
    prover: Arc<Prover>,
}

#[derive(Deserialize)]
struct Active {
    active: bool,
}

fn active(value: serde_json::Value) -> std::result::Result<Active, fl_proto::Issue> {
    fl_proto::check::read(value)
}

fn server_settings() -> RemoteSettingsPatch {
    RemoteSettingsPatch {
        enabled: Some(true),
        lan: Some(false),
        keep_awake: Some(false),
        tailscale: Some(false),
        cloudflare: Some(CloudflarePatch {
            mode: CloudflareMode::Off,
            token: None,
            hostname: None,
        }),
        background: None,
    }
}

impl RemoteControl {
    /// Reads the saved settings.
    pub fn new(mut options: RemoteOptions) -> Result<Arc<Self>> {
        let storage = Arc::new(Storage::open(&options.profile)?);
        let own: Arc<OnceLock<Weak<Self>>> = Arc::default();
        let changed: Arc<dyn Fn() + Send + Sync> = {
            let own = Arc::clone(&own);
            Arc::new(move || {
                if let Some(control) = own.get().and_then(Weak::upgrade) {
                    control.emit();
                }
            })
        };
        let devices = Devices::new(Arc::clone(&storage), Arc::clone(&changed));
        let routes = Routes::new(Arc::clone(&storage), changed);
        let notifications = Notifications::new(Arc::clone(&storage), Arc::clone(&devices));
        let hub = options
            .server
            .take()
            .map(|hooks| LinkHub::new(Arc::clone(&storage), Arc::clone(&devices), hooks));
        let control = Arc::new(Self {
            options,
            storage,
            devices,
            routes,
            streams: Arc::default(),
            notifications,
            hub,
            changes: Mutex::default(),
            prover: Arc::default(),
        });
        let _ = own.set(Arc::downgrade(&control));
        Ok(control)
    }

    /// The server side of the computer links, in server mode.
    pub fn hub(&self) -> Option<Arc<LinkHub>> {
        self.hub.clone()
    }

    /// One message a runtime of this computer sent; it may become a notification.
    pub fn observe(&self, workspace: &Arc<Workspace>, message: &fl_base::json::JsonObject) {
        self.notifications.observe(workspace, message);
    }

    /// The added computers changed: their chats notify the phone from here.
    pub fn computers_changed(&self) {
        if let Some(computers) = (self.options.computers)() {
            self.notifications
                .computers(&computers.connections(), &self.options.context.registry);
        }
    }

    /// Where the listener answers from outside right now.
    pub fn addresses(&self) -> Vec<String> {
        self.routes
            .list()
            .into_iter()
            .filter(|route| route.status == fl_proto_services::remote::RemoteRouteStatus::On)
            .filter_map(|route| route.url)
            .collect()
    }

    pub async fn start(&self) -> Result<()> {
        if self.hub.is_some() {
            self.storage.change(&server_settings()).await?;
        } else if self.storage.config().enabled {
            self.storage.change(&RemoteSettingsPatch::default()).await?;
        }
        let mut running = self.changes.lock().await;
        let blocked = self.open_listener(&mut running).await?;
        self.hold_awake(&mut running);
        self.routes.configure(blocked).await;
        Ok(())
    }

    fn listener(&self) -> Listener {
        let mut context = self.options.context.clone();
        context.lines = None;
        Listener {
            context,
            hello: Arc::clone(&self.options.hello),
            stopping: Arc::clone(&self.options.stopping),
            activity: Arc::clone(&self.options.activity),
            storage: Arc::clone(&self.storage),
            devices: Arc::clone(&self.devices),
            presence: Arc::clone(&self.options.presence),
            notifications: Arc::clone(&self.notifications),
            computers: Arc::clone(&self.options.computers),
            ui_dir: self.options.ui_dir.clone(),
            link: self.hub.clone(),
            github: self.options.github.clone(),
            prover: Arc::clone(&self.prover),
            share: Arc::default(),
        }
    }

    /// Listens when remote control is on; true when the port was taken.
    async fn open_listener(&self, running: &mut Running) -> Result<bool> {
        let config = self.storage.config();
        if config.enabled {
            tokio::fs::create_dir_all(self.options.profile.join("projectless")).await?;
            let host = if config.lan {
                Ipv4Addr::UNSPECIFIED
            } else {
                Ipv4Addr::LOCALHOST
            };
            match TcpListener::bind((host, config.port)).await {
                Ok(socket) => running.server = Some(serve(socket, self.listener().handler())?),
                Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(config.enabled && running.server.is_none())
    }

    fn hold_awake(&self, running: &mut Running) {
        running.awake.abort(fl_base::Error::cancelled());
        running.awake = Abort::new();
        let config = self.storage.config();
        if config.enabled && config.keep_awake {
            let registry = Arc::clone(&self.options.context.registry);
            keep_awake(registry, running.awake.clone());
        }
    }

    async fn close_listener(&self, running: &mut Running) {
        self.notifications.stop();
        self.devices.close();
        if let Some(server) = running.server.take() {
            server.stop().await;
        }
    }

    /// Restarts only what a change of the settings is about: phones stay connected, and a quick
    /// tunnel, which gets a new address on every start, keeps running.
    async fn apply(&self, running: &mut Running, before: &Config) -> Result<()> {
        let config = self.storage.config();
        let moved =
            (before.enabled, before.port, before.lan) != (config.enabled, config.port, config.lan);
        if moved || running.server.is_none() {
            self.close_listener(running).await;
            self.open_listener(running).await?;
        }
        self.hold_awake(running);
        self.routes
            .configure(config.enabled && running.server.is_none())
            .await;
        Ok(())
    }

    pub async fn stop(&self) {
        let mut running = self.changes.lock().await;
        running.awake.abort(fl_base::Error::cancelled());
        tokio::join!(self.close_listener(&mut running), self.routes.stop());
        self.streams.close();
        self.storage.close().await;
    }

    async fn change(&self, patch: RemoteSettingsPatch) -> Result<()> {
        let mut running = self.changes.lock().await;
        let registry = &self.options.context.registry;
        // An owned host takes over after the service was lost: an AppImage unit that pointed at a
        // vanished mount, or a Windows task that the installer of an update ended.
        let restore = patch.background == Some(true)
            && (is_app_image() || cfg!(windows))
            && (self.options.hello)().owned;
        let wanted = patch
            .background
            .filter(|background| *background != self.storage.config().background || restore);
        if wanted.is_some() {
            registry.prepare_restart().await?;
        }
        let before = self.storage.config();
        let done = async {
            let bootout = match wanted {
                Some(enabled) => {
                    let ui_dir = self.options.ui_dir.clone();
                    background(&self.options.profile, enabled, &Abort::new(), ui_dir).await?
                }
                None => None,
            };
            self.storage.change(&patch).await?;
            let Some(enabled) = wanted else {
                return self.apply(&mut running, &before).await;
            };
            self.emit();
            let handoff = Arc::clone(&self.options.handoff);
            match bootout {
                Some(bootout) => {
                    let work = async move {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        bootout().await;
                        handoff(enabled);
                    };
                    task::spawn("service bootout", Box::pin(work));
                }
                None => handoff(enabled),
            }
            Ok(())
        }
        .await;
        if done.is_err() && wanted.is_some() {
            registry.cancel_restart();
        }
        done
    }

    fn state(&self) -> RemoteState {
        let config = self.storage.config();
        RemoteState {
            enabled: config.enabled,
            port: config.port,
            lan: config.lan,
            keep_awake: config.keep_awake,
            background: config.background,
            routes: self.routes.list(),
            devices: self.devices.list(None),
        }
    }

    fn state_event(&self) -> String {
        json!({ "type": "remote.state", "state": self.state() }).to_string()
    }

    fn emit(&self) {
        if !self.streams.is_empty() {
            self.streams.send(&self.state_event());
        }
    }

    /// Answers `/v1/remote/*`; `parts` is the path without empty parts, from `v1` on.
    pub async fn handle(&self, request: Request, parts: &[String]) -> Result<Response> {
        if (self.options.stopping)() {
            return Err(refuse(503, ProblemCode::ShuttingDown, "daemon is stopping"));
        }
        let action = parts.get(2).map(String::as_str);
        let id = parts.get(3).map(String::as_str);
        if id.is_some() && action != Some("devices") {
            return Err(not_found());
        }
        let state = || json(200, &json!(self.state()));
        match action {
            None => {
                allow(&request, &["GET", "PATCH"])?;
                if request.method() == "PATCH" {
                    let patch = parse_record::<RemoteSettingsPatch>(request).await?;
                    self.change(patch).await?;
                }
                Ok(state())
            }
            Some("pairings") => {
                allow(&request, &["POST"])?;
                let pairing = self.devices.pairing(&self.routes.list())?;
                Ok(json(200, &json!(pairing)))
            }
            Some("devices") => {
                let id = id.ok_or_else(not_found)?;
                allow(&request, &["DELETE"])?;
                self.devices.revoke(id).await?;
                Ok(state())
            }
            Some("presence") => {
                allow(&request, &["POST"])?;
                let Active { active } = parse_body(request, self::active).await?;
                self.notifications.presence(active);
                if active {
                    (self.options.activity)("desktop");
                }
                Ok(json(200, &json!({ "ok": true })))
            }
            Some("test-push") => {
                allow(&request, &["POST"])?;
                let payload = RemotePushPayload {
                    kind: RemotePushKind::Done,
                    project: "Flecten".into(),
                    chat: "Flecten".into(),
                    url: "/".into(),
                    text: None,
                    approval: None,
                };
                let sent = self.notifications.send(payload, true).await;
                Ok(json(200, &json!({ "sent": sent })))
            }
            Some("events") => {
                allow(&request, &["GET"])?;
                Ok(self.streams.open(&self.state_event()))
            }
            Some(_) => Err(not_found()),
        }
    }
}
