//! The ways to the listener from outside: the local network, the tailnet and Cloudflare tunnels.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fl_base::{Abort, BoxFuture, Error, task};
use fl_daemon_core::RestartPolicy;
use fl_proto_services::remote::{
    RemoteRoute, RemoteRouteDetail as Detail, RemoteRouteKind as RouteKind,
    RemoteRouteStatus as Status,
};
use serde::Deserialize;
use tokio::process::Command;
use tokio::runtime::Handle;
use tokio::time::{sleep, timeout};

use crate::cloudflared::{Source, resolve_cloudflared};
use crate::http::{client, lock};
use crate::storage::{Mode, Storage};
use crate::tailscale::{self, route};
use crate::tunnel_record;

const QUICK: Duration = Duration::from_secs(30);
const QUICK_POLL: Duration = Duration::from_millis(500);
/// A tunnel that ends this fast with a failure got credentials Cloudflare does not accept.
const CREDENTIALS: Duration = Duration::from_secs(10);
/// How long Tailscale that is not ready yet is asked again; the pause doubles up to the last.
const TAILSCALE_FIRST: Duration = Duration::from_secs(5);
const TAILSCALE_MOST: Duration = Duration::from_secs(300);

/// What a tunnel is started with: port, mode, token and host name.
type Wanted = (u16, Mode, Option<String>, Option<String>);

struct State {
    abort: Abort,
    blocked: bool,
    tail: RemoteRoute,
    cloud: RemoteRoute,
    /// The settings of the tunnel that runs or is on its way.
    tunnel: Option<Wanted>,
    /// Ends the asking for Tailscale that the last settings began.
    tail_retry: Abort,
    restart: RestartPolicy,
    /// The running tunnel: its number and what stops it.
    child: Option<(u64, Abort)>,
    started: u64,
    binary: Option<PathBuf>,
    downloading: bool,
}

pub(crate) struct Routes {
    storage: Arc<Storage>,
    changed: Arc<dyn Fn() + Send + Sync>,
    state: Mutex<State>,
}

#[derive(Deserialize)]
struct Tunnel {
    hostname: String,
}

fn cloud_kind(mode: Mode) -> RouteKind {
    if mode == Mode::Named {
        RouteKind::CloudflareNamed
    } else {
        RouteKind::CloudflareQuick
    }
}

fn metrics_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

async fn metrics(port: u16, path: &str) -> Option<reqwest::Response> {
    let url = format!("http://127.0.0.1:{port}/{path}");
    let response = client().ok()?.get(url).send().await.ok()?;
    response.status().is_success().then_some(response)
}

/// Returns once the tunnel is connected: /ready answers 200 from then on.
async fn connected(port: u16) {
    while metrics(port, "ready").await.is_none() {
        sleep(QUICK_POLL).await;
    }
}

/// The name of a quick tunnel, once it has connected.
async fn quick(port: u16) -> Option<String> {
    let poll = async {
        loop {
            // The name is known before the tunnel connects.
            connected(port).await;
            if let Some(response) = metrics(port, "quicktunnel").await
                && let Ok(body) = response.bytes().await
                && let Ok(tunnel) = fl_base::json::from_slice::<Tunnel>(&body)
                && !tunnel.hostname.is_empty()
            {
                return tunnel.hostname;
            }
            sleep(QUICK_POLL).await;
        }
    };
    timeout(QUICK, poll).await.ok()
}

fn tunnel_command(binary: &Path, args: &[String], token: Option<&str>) -> Command {
    let mut command = Command::new(binary);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("TUNNEL_TOKEN")
        .kill_on_drop(true);
    if let Some(token) = token {
        command.env("TUNNEL_TOKEN", token);
    }
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    // A tunnel must not stay open when the daemon is killed.
    #[cfg(target_os = "linux")]
    // SAFETY: prctl is async signal safe and touches no memory of the parent.
    unsafe {
        command.pre_exec(|| {
            let kill = Some(rustix::process::Signal::KILL);
            rustix::process::set_parent_process_death_signal(kill)?;
            Ok(())
        });
    }
    command
}

impl Routes {
    /// Must be created inside a tokio runtime.
    pub(crate) fn new(storage: Arc<Storage>, changed: Arc<dyn Fn() + Send + Sync>) -> Arc<Self> {
        tunnel_record::reap(&storage.profile);
        Arc::new(Self {
            storage,
            changed,
            state: Mutex::new(State {
                abort: Abort::new(),
                blocked: false,
                tail: route(RouteKind::Tailscale, Status::Off, None),
                cloud: route(RouteKind::CloudflareQuick, Status::Off, None),
                tunnel: None,
                tail_retry: Abort::new(),
                restart: RestartPolicy::new(Handle::current()),
                child: None,
                started: 0,
                binary: None,
                downloading: false,
            }),
        })
    }

    pub(crate) fn list(&self) -> Vec<RemoteRoute> {
        let config = self.storage.config();
        let state = lock(&self.state);
        let mut routes = Vec::new();
        if state.blocked {
            routes.push(route(
                RouteKind::Lan,
                Status::Error,
                Some(Detail::PortInUse),
            ));
        } else if config.lan {
            let status = if config.enabled {
                Status::On
            } else {
                Status::Off
            };
            routes.extend(
                fl_computers::ipv4_addresses()
                    .into_iter()
                    .map(|address| RemoteRoute {
                        url: Some(format!("http://{address}:{}", config.port)),
                        ..route(RouteKind::Lan, status, None)
                    }),
            );
        }
        routes.push(state.tail.clone());
        routes.push(state.cloud.clone());
        routes
    }

    fn set_cloud(&self, cloud: RemoteRoute) {
        lock(&self.state).cloud = cloud;
    }

    /// Brings the routes in line with the settings; `blocked` says the port was taken. A tunnel
    /// whose settings did not change keeps running, and with it its address.
    pub(crate) async fn configure(self: &Arc<Self>, blocked: bool) {
        let config = self.storage.config();
        let (signal, published) = {
            let mut state = lock(&self.state);
            state.blocked = blocked;
            state.tail_retry.cancel();
            state.tail_retry = state.abort.child();
            (state.tail_retry.clone(), state.tail.status == Status::On)
        };
        self.configure_cloud();
        let url = format!("http://127.0.0.1:{}", config.port);
        let active = config.enabled && !blocked && config.tailscale;
        if published && !active {
            tailscale::withdraw(&Abort::new()).await;
        }
        let tail = tailscale::configure(active, &url, &signal).await;
        let not_ready = tail.status == Status::Error || tail.detail == Some(Detail::NotLoggedIn);
        lock(&self.state).tail = tail;
        (self.changed)();
        if active && not_ready {
            task::spawn(
                "tailscale retry",
                Arc::clone(self).publish_later(url, signal),
            );
        }
    }

    /// At login the daemon may be up before Tailscale is; the route appears once it is.
    fn publish_later(self: Arc<Self>, url: String, signal: Abort) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let mut pause = TAILSCALE_FIRST;
            while signal.sleep(pause).await.is_ok() {
                let tail = tailscale::configure(true, &url, &signal).await;
                if signal.is_aborted() {
                    return;
                }
                let published = tail.status == Status::On;
                lock(&self.state).tail = tail;
                (self.changed)();
                if published {
                    return;
                }
                pause = (pause * 2).min(TAILSCALE_MOST);
            }
        })
    }

    fn wanted(&self, state: &State) -> Option<Mode> {
        let config = self.storage.config();
        let mode = config.cloudflare.mode;
        (config.enabled && !state.blocked && mode != Mode::Off).then_some(mode)
    }

    fn configure_cloud(self: &Arc<Self>) {
        let mut state = lock(&self.state);
        let config = self.storage.config();
        let kind = cloud_kind(config.cloudflare.mode);
        let wanted = self.wanted(&state).map(|mode| {
            let named = mode == Mode::Named;
            let token = self.storage.secrets().cloudflare_token.filter(|_| named);
            let hostname = config.cloudflare.hostname.filter(|_| named);
            (config.port, mode, token, hostname)
        });
        // What runs or is planned belongs to the old settings.
        if wanted != state.tunnel {
            state.restart.cancel();
            if let Some((_, stop)) = state.child.take() {
                stop.abort(Error::cancelled());
            }
            state.tunnel.clone_from(&wanted);
        }
        if wanted.is_none() {
            state.cloud = route(kind, Status::Off, None);
            return;
        }
        if state.child.is_some() || state.restart.is_pending() {
            return;
        }
        if let Some(binary) = state.binary.clone() {
            drop(state);
            self.start_cloud(binary);
            return;
        }
        state.cloud = route(kind, Status::Starting, Some(Detail::Downloading));
        if !state.downloading {
            state.downloading = true;
            let download = Arc::clone(self).download(state.abort.clone());
            task::spawn("cloudflared download", download);
        }
        drop(state);
        (self.changed)();
    }

    fn download(self: Arc<Self>, signal: Abort) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let profile = self.storage.profile.clone();
            let found = resolve_cloudflared(&profile, &signal, &Source::default(), None).await;
            lock(&self.state).downloading = false;
            if signal.is_aborted() || self.wanted(&lock(&self.state)).is_none() {
                return;
            }
            let kind = cloud_kind(self.storage.config().cloudflare.mode);
            match found {
                Err(_) => {
                    let this = Arc::clone(&self);
                    let mut state = lock(&self.state);
                    state.cloud = route(kind, Status::Error, Some(Detail::DownloadFailed));
                    state
                        .restart
                        .schedule(Box::new(move || this.configure_cloud()));
                }
                Ok(None) => {
                    self.set_cloud(route(kind, Status::Unavailable, Some(Detail::NotInstalled)));
                }
                Ok(Some(binary)) => {
                    lock(&self.state).binary = Some(binary);
                    self.configure_cloud();
                }
            }
            (self.changed)();
        })
    }

    fn start_cloud(self: &Arc<Self>, binary: PathBuf) {
        let config = self.storage.config();
        let cloudflare = config.cloudflare;
        let named = cloudflare.mode == Mode::Named;
        let kind = cloud_kind(cloudflare.mode);
        let token = self.storage.secrets().cloudflare_token.filter(|_| named);
        let hostname = cloudflare.hostname.filter(|_| named);
        if named && (token.is_none() || hostname.is_none()) {
            self.set_cloud(route(kind, Status::Error, Some(Detail::TokenMissing)));
            return;
        }
        let mut args = vec!["tunnel".to_owned(), "--no-autoupdate".to_owned()];
        let metrics = metrics_port().ok();
        if let Some(port) = metrics {
            args.extend(["--metrics".to_owned(), format!("127.0.0.1:{port}")]);
        }
        if named {
            args.push("run".to_owned());
        } else {
            let url = format!("http://127.0.0.1:{}", config.port);
            args.extend(["--url".to_owned(), url]);
        }
        self.set_cloud(route(kind, Status::Starting, None));
        (self.changed)();
        let started = Instant::now();
        let mut child = match tunnel_command(&binary, &args, token.as_deref()).spawn() {
            Ok(child) => child,
            Err(_) => {
                self.set_cloud(route(kind, Status::Error, Some(Detail::Exited)));
                (self.changed)();
                return;
            }
        };
        let stop = Abort::new();
        let number = {
            let mut state = lock(&self.state);
            state.started += 1;
            state.child = Some((state.started, stop.clone()));
            state.started
        };
        if let Some(pid) = child.id() {
            tunnel_record::remember(&self.storage.profile, pid);
        }
        let this = Arc::clone(self);
        let watch = async move {
            let found = async {
                match (metrics, hostname) {
                    // A named tunnel keeps trying by itself and is on once it got through.
                    (Some(port), Some(hostname)) => {
                        connected(port).await;
                        Some(hostname)
                    }
                    (Some(port), None) => quick(port).await,
                    (None, _) => std::future::pending().await,
                }
            };
            tokio::pin!(found);
            let mut looking = metrics.is_some();
            let status = loop {
                tokio::select! {
                    status = child.wait() => break status,
                    _ = stop.cancelled() => {
                        let _ = child.kill().await;
                        return;
                    }
                    host = &mut found, if looking => {
                        looking = false;
                        match host {
                            Some(host) => this.ready(kind, &host, number),
                            None => { let _ = child.start_kill(); }
                        }
                    }
                }
            };
            let code = status.ok().and_then(|status| status.code());
            // cloudflared returns cli.Exit(-1) for invalid tunnel credentials.
            let invalid =
                named && started.elapsed() < CREDENTIALS && matches!(code, Some(-1 | 255));
            this.exited(kind, number, invalid, (!named).then_some(binary));
        };
        task::spawn("cloudflared", Box::pin(watch));
    }

    fn current(state: &State, number: u64) -> bool {
        state
            .child
            .as_ref()
            .is_some_and(|(current, _)| *current == number)
    }

    fn ready(&self, kind: RouteKind, hostname: &str, number: u64) {
        {
            let mut state = lock(&self.state);
            if !Self::current(&state, number) {
                return;
            }
            state.cloud = RemoteRoute {
                url: Some(format!("https://{hostname}")),
                ..route(kind, Status::On, None)
            };
            state.restart.recovered();
        }
        (self.changed)();
    }

    fn exited(
        self: &Arc<Self>,
        kind: RouteKind,
        number: u64,
        invalid: bool,
        again: Option<PathBuf>,
    ) {
        {
            let mut state = lock(&self.state);
            if !Self::current(&state, number) {
                return;
            }
            state.child = None;
            let detail = if invalid {
                Detail::TokenInvalid
            } else {
                Detail::Exited
            };
            state.cloud = route(kind, Status::Error, Some(detail));
            if let Some(binary) = again {
                let this = Arc::clone(self);
                state
                    .restart
                    .schedule(Box::new(move || this.start_cloud(binary)));
            }
        }
        (self.changed)();
    }

    /// Ends the tunnel and takes the tailnet publication back.
    pub(crate) async fn stop(&self) {
        let (child, published) = {
            let mut state = lock(&self.state);
            state.abort.abort(Error::cancelled());
            state.abort = Abort::new();
            state.restart.cancel();
            state.tunnel = None;
            (state.child.take(), state.tail.status == Status::On)
        };
        if let Some((_, stop)) = child {
            stop.abort(Error::cancelled());
        }
        if published {
            tailscale::withdraw(&Abort::new()).await;
        }
    }
}
