//! The workspaces, the presence and the late home of one daemon.

use std::path::Path;
use std::sync::{Arc, Weak};

use fl_app::ProfileProjects;
use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use fl_computers::{Presence, PresenceOptions, peer_projects, profile_models};
use fl_config::LoadEnv;
use fl_daemon_core::{
    DEFAULT_RING_LIMITS, DaemonCommands, RESUME_GRACE, RegistryOptions, Retention,
    RuntimeSpawnerOptions, ServerRuntimes, WorkspaceRegistry, create_runtime_spawner,
    runtime_command,
};

use super::DaemonOptions;
use super::services::Services;

fn daemon_commands(services: Weak<Services>) -> DaemonCommands {
    Arc::new(move |command, id, stream, workspace| {
        let services = services.upgrade()?;
        // No event tells of a deleted chat; the list is read half a second later, once it is gone.
        if command.kind() == "sessions.delete"
            && let Some(presence) = services.presence.get()
        {
            presence.refresh();
        }
        let flamewake = services.flamewake.get()?;
        flamewake
            .command(command, id, stream)
            .or_else(|| services.computers.get()?.command(command, id, workspace))
    })
}

pub(super) fn registry(
    options: &DaemonOptions,
    services: &Arc<Services>,
    profile: &Path,
    epoch: &str,
    retain: Retention,
) -> Result<WorkspaceRegistry> {
    let weak = Arc::downgrade(services);
    let (computers, server, observe) = (weak.clone(), weak.clone(), weak.clone());
    Ok(WorkspaceRegistry::new(RegistryOptions {
        home: services.home.clone(),
        server: Some(ServerRuntimes {
            spawn: Services::server_spawner(server.clone()),
            home: Arc::new(move || server.upgrade()?.link.get()?.home()),
        }),
        computers: Some(Arc::new(move |location: &str| {
            let computers = computers.upgrade().and_then(|s| s.computers.get().cloned());
            match computers {
                Some(computers) => computers.spawner(location),
                None => Err(Error::invalid("A server connects to no computers.")),
            }
        })),
        epoch: epoch.to_owned(),
        retain,
        spawn: create_runtime_spawner(RuntimeSpawnerOptions {
            command: runtime_command()?,
            home: services.home.clone(),
            profile: profile.to_owned(),
            env: options.env.clone(),
        }),
        daemon: Some(daemon_commands(weak)),
        observe: Some(Arc::new(move |workspace, message: &JsonObject| {
            if let Some(services) = observe.upgrade() {
                services.observe(workspace, message);
            }
        })),
        log: Arc::clone(&options.log),
        grace: RESUME_GRACE,
        ring: DEFAULT_RING_LIMITS,
    }))
}

pub(super) fn presence(
    options: &DaemonOptions,
    services: &Arc<Services>,
    profile: &Path,
    epoch: &str,
) -> Arc<Presence> {
    let saved = Arc::new(ProfileProjects(profile.to_owned()));
    let remote = Arc::downgrade(services);
    let env = options.env.clone();
    let config = options.text("FLECTEN_CONFIG").map(Into::into);
    Presence::new(PresenceOptions {
        projects: peer_projects(saved, options.server),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        epoch: epoch.to_owned(),
        addresses: Arc::new(move || {
            let remote = remote.upgrade().and_then(|s| s.remote.get().cloned());
            remote.map(|remote| remote.addresses()).unwrap_or_default()
        }),
        models: profile_models(profile, config, move || {
            LoadEnv::read(&|name| Services::environment(&env, name))
        }),
    })
}

/// The home opens with the first Lines command of a profile that never used Lines.
pub(super) fn wake_on_demand(services: &Arc<Services>) {
    let weak = Arc::downgrade(services);
    services.lines.set_wake(Arc::new(move || {
        let services = weak.upgrade();
        Box::pin(async move {
            let services = services?;
            if services.link.get().is_some_and(|link| link.linked()) {
                return None;
            }
            let opened = services
                .waking
                .get_or_try_init(|| services.open_home())
                .await;
            if let Err(error) = opened {
                (services.log)(&format!("could not open Lines: {error}"));
            }
            services.lines.home()
        })
    }));
}
