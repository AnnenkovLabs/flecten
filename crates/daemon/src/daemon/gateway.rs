//! The loopback API of the daemon.

use std::sync::Arc;

use fl_daemon_core::{
    ComputerRoutes, GatewayContext, RequestGuard, Routes, SSE_HEARTBEAT, WorkspaceContext,
};
use fl_daemon_remote::{
    LinkRoutes, MigrateSend, ServerHost, ServerRoutesOptions, migrate_lines, server_routes,
};
use serde_json::Value;

use super::RestartRequest;
use super::remote::Hello;
use super::services::{COMMAND_TIMEOUT, Services};
use crate::lines::Gateway;

fn server(
    services: &Arc<Services>,
    profile: &std::path::Path,
    host: Option<Arc<ServerHost>>,
) -> Routes {
    let weak = Arc::downgrade(services);
    let hub = weak.clone();
    let server = host.map(|host| {
        let hub: Arc<dyn Fn() -> Option<Arc<fl_daemon_remote::LinkHub>> + Send + Sync> =
            Arc::new(move || hub.upgrade()?.remote.get()?.hub());
        (host, hub)
    });
    let link = services.link.get().map(|client| {
        let (migrate, connect, disconnect) = (weak.clone(), Arc::clone(client), weak.clone());
        let profile = profile.to_owned();
        LinkRoutes {
            client: Arc::clone(client),
            migrate: Arc::new(move || {
                let (services, profile) = (migrate.upgrade(), profile.clone());
                Box::pin(async move {
                    let Some(services) = services else {
                        return Ok(());
                    };
                    services.close_local_lines().await?;
                    let link = services.link.get().cloned();
                    let send: MigrateSend = Arc::new(move |command: Value| {
                        let link = link.clone();
                        Box::pin(async move {
                            match (link, command) {
                                (Some(link), Value::Object(command)) => {
                                    link.forward(command, None).await
                                }
                                _ => Ok(Value::Null),
                            }
                        })
                    });
                    migrate_lines(profile, send).await
                })
            }),
            connect: Arc::new(move |url, code| connect.connect(url, code)),
            disconnect: Arc::new(move || {
                let services = disconnect.upgrade();
                Box::pin(async move {
                    match services {
                        Some(services) => services.disconnect().await,
                        None => Ok(()),
                    }
                })
            }),
        }
    });
    server_routes(ServerRoutesOptions { server, link })
}

pub(super) struct Gateways<'a> {
    pub services: &'a Arc<Services>,
    pub profile: &'a std::path::Path,
    pub epoch: &'a str,
    pub hello: Hello,
    pub host: Option<Arc<ServerHost>>,
    pub on_restart: Option<RestartRequest>,
}

pub(super) fn context(parts: Gateways<'_>, guard: RequestGuard) -> GatewayContext {
    let Gateways {
        services,
        profile,
        epoch,
        hello,
        host,
        on_restart,
    } = parts;
    let weak = Arc::downgrade(services);
    let (flamewake, remote, stopping, shutdown, restart) =
        (weak.clone(), weak.clone(), weak.clone(), weak.clone(), weak);
    let flamewake: Routes = Arc::new(move |request, parts| {
        let engine = flamewake.upgrade().and_then(|s| s.flamewake.get().cloned());
        Box::pin(async move {
            match engine {
                Some(engine) => crate::flamewake::route(engine, request, parts).await,
                None => Err(fl_daemon_core::not_found()),
            }
        })
    });
    let remote: Routes = Arc::new(move |request, parts| {
        let control = remote.upgrade().and_then(|s| s.remote.get().cloned());
        Box::pin(async move {
            match control {
                Some(control) => control.handle(request, &parts).await,
                None => Err(fl_daemon_core::not_found()),
            }
        })
    });
    GatewayContext {
        guard,
        workspaces: WorkspaceContext {
            registry: services.registry(),
            epoch: epoch.to_owned(),
            command_timeout: COMMAND_TIMEOUT,
            heartbeat: SSE_HEARTBEAT,
            lines: Some(Arc::new(Gateway(Arc::clone(&services.lines)))),
        },
        flamewake: Some(flamewake),
        remote: Some(remote),
        server: Some(server(services, profile, host)),
        computers: services
            .computers
            .get()
            .map(|computers| Arc::clone(computers) as Arc<dyn ComputerRoutes>),
        hello,
        stopping: Arc::new(move || {
            stopping
                .upgrade()
                .is_none_or(|services| services.is_stopping())
        }),
        shutdown: Arc::new(move || {
            if let Some(services) = shutdown.upgrade() {
                services.shutdown();
            }
        }),
        restart: on_restart.map(|on_restart| {
            Arc::new(move || {
                let (services, on_restart) = (restart.upgrade(), Arc::clone(&on_restart));
                Box::pin(async move {
                    match services {
                        Some(services) => services.restart(on_restart).await,
                        None => Ok(()),
                    }
                }) as fl_base::BoxFuture<'static, fl_base::Result<()>>
            }) as Arc<dyn Fn() -> _ + Send + Sync>
        }),
    }
}
