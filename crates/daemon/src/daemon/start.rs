use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use fl_base::error::ProjectLocked;
use fl_base::fs::ProcessLock;
use fl_base::paths::{
    DAEMON_HOST, DAEMON_LOCK_FILE, DAEMON_NAME, DAEMON_PROTOCOL_VERSION, DaemonRecord,
    daemon_record_path,
};
use fl_base::redact::register_secret;
use fl_base::{Abort, BoxFuture, Error, Result, codes, hash, time};
use fl_daemon_core::{
    Capabilities, DEFAULT_RING_LIMITS, DaemonHello, Limits, MAX_COMMAND_BYTES, RequestGuard,
    Retention, create_token, fetch_handler, serve,
};
use tokio::net::TcpListener;
use tokio::sync::watch;

use super::gateway::{Gateways, context};
use super::parts::{presence, registry, wake_on_demand};
use super::remote::{Hello, desktop, remote_control, server_host};
use super::services::Services;
use super::{Claim, Daemon, DaemonOptions, serving};
use crate::flamewake::{Flamewake, FlamewakeOptions};
use crate::lines::{LinesObserver, lines_home};

/// A service waits this long for the daemon it replaces.
const SERVICE_WAIT: Duration = Duration::from_secs(30);

fn running(pid: u32) -> Error {
    let message = format!("flectend already serves this profile (pid {pid})");
    let path = Path::new(DAEMON_LOCK_FILE).to_owned();
    Error::new(codes::PROJECT_LOCKED, message).with_detail(ProjectLocked { pid, path })
}

async fn claim(profile: &Path, service: bool) -> Result<Claim> {
    if !serving().insert(profile.to_owned()) {
        return Err(running(std::process::id()));
    }
    let lock = async {
        fl_base::fs::create_dir_durable(profile, Some(0o700))?;
        let wait = if service {
            SERVICE_WAIT
        } else {
            Duration::ZERO
        };
        ProcessLock::acquire(&profile.join(DAEMON_LOCK_FILE), wait).await
    };
    match lock.await {
        Ok(lock) => {
            let token = create_token();
            Ok(Claim {
                profile: profile.to_owned(),
                _secret: register_secret(&token),
                token,
                lock,
            })
        }
        Err(error) => {
            serving().remove(profile);
            Err(match error.detail::<ProjectLocked>() {
                Some(holder) => running(holder.pid),
                None => error,
            })
        }
    }
}

async fn run(
    options: DaemonOptions,
    services: &Arc<Services>,
    profile: &Path,
    token: &str,
) -> Result<DaemonRecord> {
    let epoch = hash::hex(&hash::random_bytes::<8>());
    let started_at = time::now_iso();
    let retain = match options.server {
        true => Retention::Always,
        false => options.retain.unwrap_or(match options.owned {
            true => Retention::Clients,
            false => Retention::Always,
        }),
    };
    let ring = DEFAULT_RING_LIMITS;
    let listed = registry(&options, services, profile, &epoch, retain)?;
    let _ = services.registry.set(Arc::new(listed));
    let _ = services.flamewake.set(Flamewake::new(FlamewakeOptions {
        profile: profile.to_owned(),
        server: options.server,
        env: options.env.clone(),
        log: Arc::clone(&options.log),
        registry: services.registry(),
        lines: Arc::clone(&services.lines),
    }));
    let _ = services
        .presence
        .set(presence(&options, services, profile, &epoch));

    let hello = DaemonHello {
        name: DAEMON_NAME.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol_version: DAEMON_PROTOCOL_VERSION,
        epoch: epoch.clone(),
        pid: std::process::id(),
        started_at: started_at.clone(),
        owned: options.owned,
        retain,
        capabilities: Capabilities {
            transports: ["http", "sse", "websocket"].map(str::to_owned).into(),
            resume: true,
            remote: Some(true),
            restart: options.on_restart.is_some().then_some(true),
        },
        limits: Limits {
            max_command_bytes: MAX_COMMAND_BYTES as u64,
            replay_entries: ring.max_entries as u64,
            replay_chars: ring.max_chars as u64,
        },
    };
    let hello: Hello = Arc::new(move || hello.clone());
    let host = match options.server {
        true => Some(server_host(&options, services, profile)?),
        false => None,
    };
    let remote = remote_control(
        &options,
        services,
        profile,
        &epoch,
        Arc::clone(&hello),
        host.clone(),
    )?;
    let _ = services.remote.set(Arc::clone(&remote));
    if !options.server {
        desktop(&options, services, profile, &epoch)?;
    }

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port)).await?;
    let port = listener.local_addr()?.port();
    let gateway = context(
        Gateways {
            services,
            profile,
            epoch: &epoch,
            hello,
            host,
            on_restart: options.on_restart.clone(),
        },
        RequestGuard::new(token, port),
    );
    let server = serve(listener, fetch_handler(gateway))?;
    if let Ok(mut slot) = services.server.lock() {
        *slot = Some(server);
    }
    remote.start().await?;

    let record = DaemonRecord {
        name: DAEMON_NAME.to_owned(),
        pid: std::process::id(),
        url: format!("http://{DAEMON_HOST}:{port}"),
        token: token.to_owned(),
        protocol_version: DAEMON_PROTOCOL_VERSION,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        epoch,
        started_at,
        owned: options.owned,
    };
    let data = format!("{}\n", serde_json::to_string(&record)?).into_bytes();
    fl_base::fs::write_atomic(
        &daemon_record_path(profile),
        data,
        Some(0o600),
        &Abort::new(),
    )
    .await?;
    if let Some(flamewake) = services.flamewake.get() {
        flamewake.start().await;
    }
    if let Some(computers) = services.computers.get() {
        computers.start();
    }
    Ok(record)
}

async fn open_lines(services: &Arc<Services>, server: bool) -> Result<()> {
    if let Some(link) = services.link.get().filter(|link| link.linked()) {
        link.start();
        return services.open_link_home();
    }
    let used = services
        .home
        .as_ref()
        .is_some_and(|home| Path::new(home).join("lines.json").exists());
    if server || used {
        services.open_home().await
    } else {
        wake_on_demand(services);
        Ok(())
    }
}

/// Starts the headless core of a profile. Another live one fails with `project_locked`, its pid in
/// the message.
pub fn start_daemon(options: DaemonOptions) -> BoxFuture<'static, Result<Arc<Daemon>>> {
    Box::pin(async move {
        let profile = std::path::absolute(&options.profile)?;
        let config = options.text("FLECTEN_CONFIG");
        let home = lines_home(&profile, config.as_deref().map(Path::new))?;
        let claim = claim(&profile, options.service).await?;
        let token = claim.token.clone();
        let (over, stopped) = watch::channel(false);
        let services = Arc::new(Services {
            lines: Arc::new(LinesObserver::default()),
            home,
            log: Arc::clone(&options.log),
            registry: OnceLock::new(),
            flamewake: OnceLock::new(),
            presence: OnceLock::new(),
            remote: OnceLock::new(),
            link: OnceLock::new(),
            computers: OnceLock::new(),
            server: Mutex::default(),
            claim: Mutex::new(Some(claim)),
            waking: tokio::sync::OnceCell::new(),
            restarting: AtomicBool::new(false),
            shutdown_requested: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            over,
        });
        let server = options.server;
        let started = async {
            let record = run(options, &services, &profile, &token).await?;
            open_lines(&services, server).await?;
            Ok(record)
        };
        match started.await {
            Ok(record) => Ok(Arc::new(Daemon {
                record,
                services,
                stopped,
            })),
            Err(error) => {
                services.halt().await;
                Err(error)
            }
        }
    })
}
