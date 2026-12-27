use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::strings::Utf8Decoder;
use fl_base::{Abort, BoxFuture, Result};
use fl_ports::{KillSignal, OutputChannel, TerminalLimits};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Child;
use tokio::time::{sleep, timeout};

use super::{
    CommandLine, DRAIN, OutputEnds, ProcessExit, ProcessScope, ResourceMonitor, kill_process_tree,
    read_in_order, with_resource_limits,
};

const TERMINATE_GRACE: Duration = Duration::from_millis(1500);
const MONITOR_INTERVAL: Duration = Duration::from_millis(100);
/// Two ends of this size and their marker stay below 2 MiB.
const MAX_END_BYTES: usize = 1024 * 1024 - 512;

/// Receives each piece of output; the process waits while its pipes are full.
pub type OutputSink =
    Arc<dyn Fn(String, OutputChannel) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// A command to run to its end.
pub struct CommandRun {
    pub command: CommandLine,
    pub cwd: PathBuf,
    /// Everything the command finds in its environment.
    pub environment: BTreeMap<String, OsString>,
    pub timeout: Duration,
    pub limits: Option<TerminalLimits>,
    /// When it fails the command goes on without it.
    pub on_output: Option<OutputSink>,
}

/// What ended a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandEnd {
    Finished,
    TimedOut,
    Aborted,
}

/// A command after its end.
pub struct CommandOutput {
    pub end: CommandEnd,
    pub exit: ProcessExit,
    /// Both pipes in the order of their arrival.
    pub output: OutputEnds,
    /// The broken limit that ended it.
    pub resource_error: Option<String>,
}

/// Runs a command until it ends, takes too long or `abort` fires. Whatever it left behind ends with
/// it. `Err` means that it did not start.
pub fn run_command(run: CommandRun, abort: &Abort) -> BoxFuture<'static, Result<CommandOutput>> {
    let abort = abort.clone();
    Box::pin(async move {
        if abort.is_aborted() {
            return Ok(CommandOutput {
                end: CommandEnd::Aborted,
                exit: ProcessExit::default(),
                output: OutputEnds::new(0),
                resource_error: None,
            });
        }
        let scope = ProcessScope::new();
        let mut child = start(&run, &scope)?;
        // A child that was never waited for has an id.
        let root = child.id().unwrap_or_default();
        scope.attach(root);
        let guard = KillOnDrop(root);

        let output = Arc::new(Mutex::new(OutputEnds::new(MAX_END_BYTES)));
        let mut pipes: Vec<BoxFuture<'static, ()>> = Vec::new();
        if let Some(pipe) = child.stdout.take() {
            let on_output = run.on_output.clone();
            let output = output.clone();
            pipes.push(Box::pin(read(
                pipe,
                OutputChannel::Stdout,
                output,
                on_output,
            )));
        }
        if let Some(pipe) = child.stderr.take() {
            let output = output.clone();
            pipes.push(Box::pin(read(
                pipe,
                OutputChannel::Stderr,
                output,
                run.on_output,
            )));
        }
        let mut readers = read_in_order(pipes);
        let limit_error = Arc::new(Mutex::new(None));
        let monitor = run.limits.map(|limits| {
            let limit_error = limit_error.clone();
            ResourceMonitor::start(
                root,
                cfg!(unix),
                limits,
                MONITOR_INTERVAL,
                Box::new(move |message| {
                    *lock(&limit_error) = Some(message);
                    kill_process_tree(root, KillSignal::Kill, cfg!(unix));
                }),
            )
        });

        let (end, exit) = tokio::select! {
            exit = child.wait() => (CommandEnd::Finished, Some(exit)),
            () = sleep(run.timeout) => (CommandEnd::TimedOut, None),
            _ = abort.cancelled() => (CommandEnd::Aborted, None),
        };
        let exit = match exit {
            Some(exit) => exit,
            None => stop(&mut child, root).await,
        };
        drop(monitor);
        drop(guard);
        let all = async { while readers.join_next().await.is_some() {} };
        let _ = timeout(DRAIN, all).await;
        readers.shutdown().await;

        let output = std::mem::replace(&mut *lock(&output), OutputEnds::new(0));
        let resource_error = lock(&limit_error).take();
        Ok(CommandOutput {
            end,
            exit: exit.map(ProcessExit::from).unwrap_or_default(),
            output,
            resource_error,
        })
    })
}

fn start(run: &CommandRun, scope: &ProcessScope) -> Result<Child> {
    let line = match &run.limits {
        Some(limits) => with_resource_limits(run.command.clone(), limits),
        None => run.command.clone(),
    };
    let (name, token) = scope.variable();
    let mut command = line.session_command();
    command
        .current_dir(&run.cwd)
        .env_clear()
        .envs(&run.environment)
        .envs(line.script_variable())
        .env(name, token)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(command.spawn()?)
}

/// Asks the whole tree to end and forces it after a grace period.
async fn stop(child: &mut Child, root: u32) -> std::io::Result<std::process::ExitStatus> {
    kill_process_tree(root, KillSignal::Terminate, cfg!(unix));
    match timeout(TERMINATE_GRACE, child.wait()).await {
        Ok(exit) => exit,
        Err(_) => {
            kill_process_tree(root, KillSignal::Kill, cfg!(unix));
            child.wait().await
        }
    }
}

/// Whatever a command left behind ends with it, also when its future is dropped.
struct KillOnDrop(u32);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        kill_process_tree(self.0, KillSignal::Kill, cfg!(unix));
    }
}

async fn read(
    mut pipe: impl AsyncRead + Unpin,
    channel: OutputChannel,
    output: Arc<Mutex<OutputEnds>>,
    mut on_output: Option<OutputSink>,
) {
    let mut decoder = Utf8Decoder::without_mark();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = pipe.read(&mut buffer).await.unwrap_or(0);
        // Before the wait for the sink, in which the other pipe may go on.
        lock(&output).push(&buffer[..read]);
        let text = if read == 0 {
            decoder.finish()
        } else {
            decoder.push(&buffer[..read])
        };
        // The pipe is read on after a failure, or the process would wait for room in it.
        if !text.is_empty()
            && let Some(sink) = &on_output
            && sink(text, channel).await.is_err()
        {
            on_output = None;
        }
        if read == 0 {
            return;
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
