use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use fl_base::lines::pump_lines;
use fl_base::{BoxFuture, Error, Result, task};
use futures_util::future::join;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

/// One event line of a runtime never exceeds this many UTF-16 units.
pub const MAX_RUNTIME_LINE_CHARS: usize = 8 * 1024 * 1024;
/// A runtime gives itself 5 s to shut down; after that the daemon stops waiting.
const STOP_TIMEOUT: Duration = Duration::from_secs(6);
/// A grandchild that inherited a pipe must not hold the exit report forever.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

/// Receives what one runtime does. The calls may come from any thread, also from inside `stop`.
pub trait RuntimeHandlers: Send + Sync {
    /// One message, without the end of the line.
    fn line(&self, line: &str);
    /// A message was too long and is lost.
    fn oversize(&self);
    fn stderr(&self, line: &str);
    /// The last call: a runtime that `stop` ended reports its exit before `stop` resolves.
    fn exit(&self, code: Option<i32>, signal: Option<&str>);
}

/// The harness of one workspace, here or on another computer.
pub trait RuntimeProcess: Send + Sync {
    fn pid(&self) -> u32;
    /// Queues one line. A runtime that is gone ignores it: its exit fails the pending requests.
    fn send(&self, line: &str);
    /// Begins at the call: asks the runtime to end and resolves once it has.
    fn stop(&self) -> BoxFuture<'static, ()>;
}

/// Starts the runtime of a folder: its path, whether it is projectless, and who listens.
pub type RuntimeSpawner = Arc<
    dyn Fn(&str, bool, Arc<dyn RuntimeHandlers>) -> Result<Arc<dyn RuntimeProcess>> + Send + Sync,
>;

/// How runtimes of this computer are started.
pub struct RuntimeSpawnerOptions {
    /// The program and its arguments, see `runtime_command`.
    pub command: Vec<OsString>,
    /// The folder of the home of Lines.
    pub home: Option<String>,
    pub profile: PathBuf,
    /// The whole environment of the runtimes; the daemon adds its own variables.
    pub env: HashMap<OsString, OsString>,
}

static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// Names the agent, which enters itself again as a workspace runtime. Its `main` calls this first:
/// once an update has replaced the file, Linux names a running program `<path> (deleted)`, and a
/// restart could not find the new one. The first call counts.
pub fn set_runtime_program(program: PathBuf) {
    PROGRAM.get_or_init(|| program);
}

/// The program and arguments of a runtime. There is no fallback to the running program: any other
/// than the agent would start itself without end.
pub fn runtime_command() -> Result<Vec<OsString>> {
    let program = PROGRAM
        .get()
        .ok_or_else(|| Error::internal("the program of the runtimes is not set"))?;
    Ok(vec![program.clone().into_os_string()])
}

/// Starts the harness of one workspace as a child that speaks JSON lines on its pipes. A crash or a
/// runaway run stays inside that child: the daemon and the other workspaces keep answering. The
/// child ends when its stdin does, so it does not outlive a daemon that was killed.
pub fn create_runtime_spawner(options: RuntimeSpawnerOptions) -> RuntimeSpawner {
    Arc::new(move |cwd, projectless, handlers| {
        let mut child = command(&options, cwd, projectless)?.spawn()?;
        let (Some(pid), Some(stdin)) = (child.id(), child.stdin.take()) else {
            return Err(Error::internal("the runtime has no pipes"));
        };
        let (input, lines) = mpsc::unbounded_channel();
        let (kill, killed) = watch::channel(false);
        let (over, finished) = watch::channel(false);
        task::spawn("runtime input", Box::pin(write_lines(stdin, lines)));
        task::spawn(
            "runtime",
            Box::pin(async move {
                supervise(child, handlers, killed).await;
                over.send_replace(true);
            }),
        );
        Ok(Arc::new(ChildRuntime {
            pid,
            input: Mutex::new(Some(input)),
            kill: Arc::new(kill),
            finished,
        }))
    })
}

fn command(options: &RuntimeSpawnerOptions, cwd: &str, projectless: bool) -> Result<Command> {
    let Some((program, arguments)) = options.command.split_first() else {
        return Err(Error::internal("the runtime has no command"));
    };
    let switch = |on| if on { "1" } else { "0" };
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(cwd)
        .env_clear()
        .envs(&options.env)
        .env("FLECTEN_CWD", cwd)
        .env(
            "FLECTEN_LINES",
            switch(options.home.as_deref() == Some(cwd)),
        )
        .env("FLECTEN_PROFILE", &options.profile)
        .env("FLECTEN_PROJECTLESS", switch(projectless))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    Ok(command)
}

struct ChildRuntime {
    pid: u32,
    /// Nothing once the runtime was asked to end.
    input: Mutex<Option<mpsc::UnboundedSender<String>>>,
    kill: Arc<watch::Sender<bool>>,
    finished: watch::Receiver<bool>,
}

impl RuntimeProcess for ChildRuntime {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn send(&self, line: &str) {
        if let Some(input) = self
            .input
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            let _ = input.send(format!("{line}\n"));
        }
    }

    fn stop(&self) -> BoxFuture<'static, ()> {
        // The writer closes stdin after the lines that are already queued.
        self.input
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let mut finished = self.finished.clone();
        let kill = Arc::clone(&self.kill);
        Box::pin(async move {
            if timeout(STOP_TIMEOUT, finished.wait_for(|over| *over))
                .await
                .is_err()
            {
                kill.send_replace(true);
                let _ = finished.wait_for(|over| *over).await;
            }
        })
    }
}

async fn write_lines(mut stdin: ChildStdin, mut lines: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = lines.recv().await {
        if stdin.write_all(line.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn supervise(
    mut child: Child,
    handlers: Arc<dyn RuntimeHandlers>,
    mut killed: watch::Receiver<bool>,
) {
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let drained = {
        let line = Arc::clone(&handlers);
        let oversize = Arc::clone(&handlers);
        let error = Arc::clone(&handlers);
        let long_error = Arc::clone(&handlers);
        async move {
            let output = async move {
                let Some(stdout) = stdout else { return };
                let on_line = Box::new(move |text: &str| line.line(text));
                let on_oversize = Box::new(move || oversize.oversize());
                let _ = pump_lines(
                    Box::new(stdout),
                    MAX_RUNTIME_LINE_CHARS,
                    on_line,
                    on_oversize,
                )
                .await;
            };
            let errors = async move {
                let Some(stderr) = stderr else { return };
                let on_line = Box::new(move |text: &str| error.stderr(text));
                let on_oversize = Box::new(move || {
                    long_error.stderr("[stderr line truncated: exceeded size limit]");
                });
                let _ = pump_lines(
                    Box::new(stderr),
                    MAX_RUNTIME_LINE_CHARS,
                    on_line,
                    on_oversize,
                )
                .await;
            };
            join(output, errors).await;
        }
    };
    let mut drained = Box::pin(drained);
    let ended = async {
        tokio::select! {
            status = child.wait() => return status,
            Ok(_) = killed.wait_for(|kill| *kill) => {}
        }
        let _ = child.start_kill();
        child.wait().await
    };
    let mut ended = Box::pin(ended);
    let status = tokio::select! {
        status = &mut ended => {
            let _ = timeout(DRAIN_TIMEOUT, drained).await;
            status
        }
        () = &mut drained => ended.await,
    };
    let status = status.ok();
    handlers.exit(
        status.and_then(|status| status.code()),
        signal(status).as_deref(),
    );
}

#[cfg(unix)]
fn signal(status: Option<ExitStatus>) -> Option<String> {
    let number = std::os::unix::process::ExitStatusExt::signal(&status?)?;
    Some(fl_base::process::signal_name(number))
}

#[cfg(not(unix))]
fn signal(_: Option<ExitStatus>) -> Option<String> {
    None
}
