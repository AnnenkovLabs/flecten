//! Remote control, and either end of the link between a computer and a server.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use fl_app::ProfileProjects;
use fl_app::daemon::{HOOK, valid_signature};
use fl_base::paths::DAEMON_HOST;
use fl_base::{BoxFuture, Result, task};
use fl_computers::{Computers, ComputersOptions, local_projects};
use fl_config::load_secrets;
use fl_daemon_core::{DaemonHello, SSE_HEARTBEAT, WorkspaceContext};
use fl_daemon_remote::{
    GitHubHook, HubHooks, LinkClient, LinkClientOptions, RemoteControl, RemoteOptions, ServerHost,
    ServerHostOptions, server_name,
};
use fl_proto_services::remote::REMOTE_DEFAULT_PORT;
use serde_json::{Value, json};

use super::DaemonOptions;
use super::services::{COMMAND_TIMEOUT, Services};
use crate::lines::Observed;

pub(super) type Hello = Arc<dyn Fn() -> DaemonHello + Send + Sync>;

struct Deliveries {
    profile: PathBuf,
    services: Weak<Services>,
}

impl GitHubHook for Deliveries {
    fn verify(&self, raw: Vec<u8>, signature: Option<String>) -> BoxFuture<'static, bool> {
        let profile = self.profile.clone();
        Box::pin(async move {
            let secrets = load_secrets(&profile, vec![HOOK.to_owned()]).await;
            let secret = secrets.get(HOOK).map(String::as_str).unwrap_or_default();
            valid_signature(secret, &raw, signature.as_deref())
        })
    }

    fn deliver(&self, id: String, event: String, body: String) {
        if let Some(services) = self.services.upgrade() {
            let delivery =
                json!({ "kind": "github.delivery", "id": id, "event": event, "body": body });
            services.lines.send(delivery);
        }
    }
}

fn activity(services: &Weak<Services>, device: &str) {
    if let Some(services) = services.upgrade() {
        services
            .lines
            .send(json!({ "kind": "activity", "device": device }));
    }
}

/// The host of a server: `server.*` commands.
pub(super) fn server_host(
    options: &DaemonOptions,
    services: &Arc<Services>,
    profile: &std::path::Path,
) -> Result<Arc<ServerHost>> {
    let url = options
        .text("FLECTEN_SERVER_URL")
        .unwrap_or_else(|| format!("http://{DAEMON_HOST}:{REMOTE_DEFAULT_PORT}"));
    let config = options.text("FLECTEN_CONFIG");
    let (hub, home, stop, start) = (
        Arc::downgrade(services),
        services.home.clone(),
        Arc::downgrade(services),
        Arc::downgrade(services),
    );
    Ok(ServerHost::new(ServerHostOptions {
        profile: profile.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        url,
        name: server_name(profile, config.as_deref())?,
        registry: services.registry(),
        hub: Arc::new(move || hub.upgrade()?.remote.get()?.hub()),
        home: Arc::new(move || home.clone()),
        stop_lines: Arc::new(move || {
            let services = stop.upgrade();
            Box::pin(async move {
                match services {
                    Some(services) => services.close_home().await,
                    None => Ok(()),
                }
            })
        }),
        start_lines: Arc::new(move || {
            let services = start.upgrade();
            Box::pin(async move {
                match services {
                    Some(services) => services.open_home().await,
                    None => Ok(()),
                }
            })
        }),
        command_timeout: COMMAND_TIMEOUT,
    }))
}

fn hub_hooks(services: &Arc<Services>, host: Arc<ServerHost>) -> HubHooks {
    let weak = Arc::downgrade(services);
    let (observe, active, online) = (weak.clone(), weak.clone(), weak);
    let home = services.home.clone();
    HubHooks {
        registry: services.registry(),
        home: Arc::new(move || home.clone()),
        observe: Arc::new(move |id, cwd, message| {
            if let Some(services) = observe.upgrade() {
                let workspace = Observed::Linked {
                    id: id.to_owned(),
                    cwd: cwd.to_owned(),
                };
                services.lines.observe(&workspace, message);
            }
        }),
        activity: Arc::new(move || activity(&active, "desktop")),
        online: Arc::new(move |computer, up| {
            if let Some(services) = online.upgrade() {
                let link = json!({ "kind": "link", "computerId": computer, "online": up });
                services.lines.send(link);
            }
        }),
        execute: Arc::new(move |command: Value| host.run(command)),
        command_timeout: COMMAND_TIMEOUT,
    }
}

/// Makes the listener for paired devices; `host` puts it in server mode.
pub(super) fn remote_control(
    options: &DaemonOptions,
    services: &Arc<Services>,
    profile: &std::path::Path,
    epoch: &str,
    hello: Hello,
    host: Option<Arc<ServerHost>>,
) -> Result<Arc<RemoteControl>> {
    let weak = Arc::downgrade(services);
    let (stopping, active, computers, handoff) =
        (weak.clone(), weak.clone(), weak.clone(), weak.clone());
    let github = host.is_some().then(|| {
        Arc::new(Deliveries {
            profile: profile.to_owned(),
            services: weak,
        }) as Arc<dyn GitHubHook>
    });
    let Some(presence) = services.presence.get() else {
        return Err(fl_base::Error::internal("presence comes first"));
    };
    RemoteControl::new(RemoteOptions {
        context: WorkspaceContext {
            registry: services.registry(),
            epoch: epoch.to_owned(),
            command_timeout: COMMAND_TIMEOUT,
            heartbeat: SSE_HEARTBEAT,
            lines: None,
        },
        hello,
        stopping: Arc::new(move || {
            stopping
                .upgrade()
                .is_none_or(|services| services.is_stopping())
        }),
        activity: Arc::new(move |device| activity(&active, device)),
        profile: profile.to_owned(),
        presence: Arc::clone(presence),
        computers: Arc::new(move || computers.upgrade()?.computers.get().cloned()),
        ui_dir: options.text("FLECTEN_UI_DIR").map(PathBuf::from),
        handoff: Arc::new(move |enabled| {
            if let Some(services) = handoff.upgrade() {
                services
                    .restarting
                    .store(enabled, std::sync::atomic::Ordering::SeqCst);
                services.shutdown();
            }
        }),
        server: host.map(|host| hub_hooks(services, host)),
        github,
    })
}

/// What a computer that is not a server has: the link to one and the computers it added.
pub(super) fn desktop(
    options: &DaemonOptions,
    services: &Arc<Services>,
    profile: &std::path::Path,
    epoch: &str,
) -> Result<()> {
    let weak = Arc::downgrade(services);
    let (changed, online) = (weak.clone(), weak.clone());
    let link = LinkClient::new(LinkClientOptions {
        profile: profile.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        registry: services.registry(),
        command_timeout: COMMAND_TIMEOUT,
        changed: Arc::new(move |state| {
            if let Some(services) = changed.upgrade() {
                services.announce_link(&state);
            }
        }),
        online: Arc::new(move || {
            if let Some(services) = online.upgrade() {
                services.link_online();
            }
        }),
    });
    let _ = services.link.set(Arc::clone(&link));
    let (registry, announce) = (services.registry(), services.registry());
    let (observe, running, refresh) = (weak.clone(), weak.clone(), weak);
    let saved = Arc::new(ProfileProjects(profile.to_owned()));
    let computers = Computers::new(ComputersOptions {
        profile: profile.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        epoch: epoch.to_owned(),
        env: Arc::new(options.env.clone()),
        registry: Arc::new(move || Ok(Arc::clone(&registry))),
        announce: Arc::new(move |message| announce.announce(&message)),
        observe: Some(Arc::new(move || {
            let remote = observe.upgrade().and_then(|s| s.remote.get().cloned());
            if let Some(remote) = remote {
                remote.computers_changed();
            }
        })),
        projects: local_projects(saved, Some(link.server_projects()), services.home.is_some()),
        running: Arc::new(move || {
            let presence = running.upgrade().and_then(|s| s.presence.get().cloned());
            presence.map_or(0, |presence| presence.running())
        }),
        refresh: Arc::new(move || {
            // Its own task: the caller may hold what presence reads.
            let presence = refresh.upgrade().and_then(|s| s.presence.get().cloned());
            if let Some(presence) = presence {
                task::spawn(
                    "presence refresh",
                    Box::pin(async move { presence.refresh() }),
                );
            }
        }),
        network: Default::default(),
        log: Arc::clone(&services.log),
    })?;
    let _ = services.computers.set(computers);
    Ok(())
}
