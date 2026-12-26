//! The process behind a window: commands come in as lines of JSON, answers and events go out the
//! same way.

mod browser;
mod events;
mod facts;
mod input;
mod open;
mod output;
mod queued;
mod role;
mod running;
mod storage_gate;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_base::fs::ProcessLock;
use fl_base::{Abort, Result, env, task};
use fl_session_host::{BrokerOptions, SidecarBroker};
use tokio::io::AsyncRead;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use input::{Incoming, Lines, parse, read_lines};
use open::Boot;
use output::{Output, Sink, startup_failure};
use queued::queued;
use role::become_primary;
use running::Sidecar;
use storage_gate::StorageGate;

/// After this the process ends, whatever still hangs.
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(5);

const WORKERS: usize = 4;

/// The workspace a sidecar works in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidecarArgs {
    pub cwd: PathBuf,
    /// `cwd` only holds the state of chats without a project.
    pub projectless: bool,
}

impl SidecarArgs {
    /// What the program that starts the sidecar set in the environment.
    pub fn from_env() -> Result<Self> {
        let cwd = env::product("CWD").map(|cwd| cwd.trim().to_owned());
        Ok(Self {
            cwd: match cwd.filter(|cwd| !cwd.is_empty()) {
                Some(cwd) => cwd.into(),
                None => std::env::current_dir()?,
            },
            projectless: env::product("PROJECTLESS").as_deref() == Some("1"),
        })
    }
}

/// Runs the sidecar until its input ends or the system asks it to stop.
pub fn run_sidecar(args: &SidecarArgs) -> ExitCode {
    // An earlier process may have crashed in the middle of its commands.
    std::thread::spawn(fl_exec::end_orphans);
    let Ok((pipe, rest)) = queued(Box::new(std::io::stdout())) else {
        return ExitCode::FAILURE;
    };
    let output = Output::new(Box::new(pipe));
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        // The work is waiting for models, files and programs; heavy steps have threads of their own.
        .worker_threads(cores.min(WORKERS))
        .enable_all()
        .build();
    let ended = runtime.map_err(Into::into).and_then(|runtime| {
        let ended = runtime.block_on(async {
            let stop = Abort::new();
            stop_on_signals(&stop);
            serve(args, Box::new(tokio::io::stdin()), &output, stop).await
        });
        // The thread that waits for the input cannot be woken.
        runtime.shutdown_background();
        ended
    });
    if let Err(error) = &ended {
        output.local(&startup_failure(error));
    }
    crate::service::dispose::mark("ended");
    rest.written(SHUTDOWN_LIMIT);
    crate::service::dispose::mark("written");
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn stop_on_signals(stop: &Abort) {
    let stop = stop.clone();
    let wait = async move {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            let Ok(mut terminated) = signal(SignalKind::terminate()) else {
                return;
            };
            tokio::select! {
                _ = terminated.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
        stop.cancel();
    };
    task::spawn("signals", Box::pin(wait));
}

/// Works through the commands of `input`: first the storage, then the workspace, then the project.
async fn serve(
    args: &SidecarArgs,
    input: Box<dyn AsyncRead + Send + Unpin>,
    output: &Arc<Output>,
    stop: Abort,
) -> Result<()> {
    let started = Instant::now();
    let (queue, mut lines) = unbounded_channel();
    read_lines(input, output.clone(), queue.clone(), stop.clone());
    let gate = StorageGate::new(&args.cwd, output.clone());
    let migration_ms = tokio::select! {
        biased;
        moved = open_storage(&gate, &mut lines) => moved,
        _ = stop.cancelled() => return Ok(()),
    };
    let Some(lock) = become_primary(&args.cwd, &mut lines, output, &stop).await? else {
        return Ok(());
    };
    let boot = Boot {
        started,
        migration_ms,
    };
    let served = primary(args, gate, boot, &lock, (queue, lines), output, &stop).await;
    lock.release();
    if let Some(broker) = output.broker() {
        broker.cleanup_sync();
    }
    served
}

/// Answers commands about the storage until it is ready. Gives the time its move took.
async fn open_storage(gate: &Arc<StorageGate>, lines: &mut Lines) -> Option<f64> {
    gate.initialize().await;
    if !gate.is_blocked() {
        return None;
    }
    let started = Instant::now();
    while gate.is_blocked() {
        let incoming = tokio::select! {
            () = gate.opened() => break,
            Some(incoming) = lines.recv() => incoming,
        };
        let Incoming::Line(line, sink) = incoming else {
            continue;
        };
        let Some(command) = parse(&line, &sink, |_| true) else {
            continue;
        };
        match gate.command(command.kind()).await {
            Ok(reply) => sink.respond(command.request_id(), reply),
            Err(error) => sink.fail(command.request_id(), &error),
        }
    }
    Some(started.elapsed().as_secs_f64() * 1_000.0)
}

/// Lets other processes come before the project is open: their commands wait like all others.
fn let_attach(
    args: &SidecarArgs,
    lock: &ProcessLock,
    queue: UnboundedSender<Incoming>,
    output: &Output,
) -> Result<()> {
    if lock.path().is_none() {
        return Ok(());
    }
    let greeted = queue.clone();
    let broker = SidecarBroker::start(BrokerOptions {
        cwd: args.cwd.clone(),
        on_attach: Box::new(move |client| {
            let _ = greeted.send(Incoming::Attached(client.clone()));
        }),
        on_line: Box::new(move |line, client| {
            let _ = queue.send(Incoming::Line(line, Sink::Attached(client.clone())));
        }),
    })?;
    let endpoint = broker.endpoint().clone();
    output.set_broker(Arc::new(broker));
    lock.publish_endpoint(endpoint)
}

async fn primary(
    args: &SidecarArgs,
    gate: Arc<StorageGate>,
    boot: Boot,
    lock: &ProcessLock,
    (queue, mut lines): (UnboundedSender<Incoming>, Lines),
    output: &Arc<Output>,
    stop: &Abort,
) -> Result<()> {
    let_attach(args, lock, queue, output)?;
    let sidecar = tokio::select! {
        biased;
        _ = stop.cancelled() => return Ok(()),
        sidecar = Sidecar::open(args, output, gate, boot) => sidecar?,
    };
    output.local(&sidecar.status().await?);
    sidecar.warm_up(args.projectless);
    loop {
        tokio::select! {
            // What came before the end of the input is started first.
            biased;
            Some(incoming) = lines.recv() => sidecar.take(incoming),
            _ = stop.cancelled() => break,
        }
    }
    // An end that hangs must not keep the workspace.
    let _ = tokio::time::timeout(SHUTDOWN_LIMIT, sidecar.close(lock)).await;
    Ok(())
}

impl Sidecar {
    /// Ends the app in order and lets the next process into the workspace.
    async fn close(&self, lock: &ProcessLock) {
        crate::service::dispose::mark("close");
        let telemetry = self.telemetry().clone();
        let sent = task::spawn(
            "telemetry",
            Box::pin(async move { telemetry.shutdown().await }),
        );
        if let Some(schedules) = &self.runtime.schedules {
            schedules.dispose().await;
        }
        // Whatever could not be closed, the process ends.
        let _ = self.runtime.app.dispose().await;
        crate::service::dispose::mark("disposed");
        self.unfollow();
        lock.release();
        if let Some(broker) = self.output.broker() {
            broker.close().await;
        }
        crate::service::dispose::mark("broker closed");
        let (_, _) = tokio::join!(self.runtime.app.diagnostics.flush(), sent);
        crate::service::dispose::mark("telemetry");
    }
}
