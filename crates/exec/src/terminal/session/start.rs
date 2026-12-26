use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Error, Result};
use fl_ports::{KillSignal, TerminalLimits, TerminalSettings, TerminalStart};
use tokio::sync::{oneshot, watch};

use super::super::buffer::OutputBuffer;
use super::super::environment::{build_environment, build_interactive_environment};
use super::super::listeners::Listeners;
use super::super::pty::{self, PtyProcess};
use super::super::screen::Vt100Screen;
use super::super::shell::{interactive_shell_args, resolve_shell, shell_args};
use super::super::{TERMINAL_START_FAILED, check_folder};
use super::{PtySession, Shared, State, positive};
use crate::os_sandbox::{detect_sandbox, sandbox_command};
use crate::process::{
    CommandLine, ProcessExit, ProcessScope, kill_process_tree, with_resource_limits,
};

const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;

impl PtySession {
    /// Opens a terminal with what `start` names and `settings` for the rest.
    pub fn start(id: &str, start: TerminalStart, settings: &TerminalSettings) -> Result<Self> {
        if start.cwd.as_os_str().is_empty() {
            return Err(Error::invalid("Terminal cwd is required"));
        }
        let cols = positive(start.cols.unwrap_or(DEFAULT_COLS), "cols")?;
        let rows = positive(start.rows.unwrap_or(DEFAULT_ROWS), "rows")?;
        let scrollback = positive(
            start.scrollback.unwrap_or(settings.scrollback),
            "scrollback",
        )?;
        let limit = start.timeout.or(settings.session_timeout);
        if limit == Some(Duration::ZERO) {
            return Err(Error::invalid("timeoutMs must be a positive integer"));
        }
        let wanted = start.shell.as_deref().unwrap_or(&settings.shell);
        let shell = resolve_shell(wanted)
            .ok_or_else(|| start_failed(format!("Shell not found: {wanted}")))?;
        check_folder(&start.cwd).map_err(|error| start_failed(error.message))?;
        let limits = (!start.interactive).then(|| start.limits.unwrap_or(settings.limits));
        let process = spawn(&start, settings, &shell, limits.as_ref(), (cols, rows))?;
        let root = process.root;
        let lines = scrollback as usize;
        let shared = Arc::new(Shared {
            id: id.to_owned(),
            cwd: start.cwd,
            shell,
            scrollback,
            ansi: start.ansi.unwrap_or(settings.ansi),
            started_at: now_ms(),
            root,
            pty: Mutex::new(Some(process.pty)),
            state: Mutex::new(State {
                cols,
                rows,
                output: OutputBuffer::new(lines),
                screen: Vt100Screen::new(cols, rows, lines),
                running: true,
                finished: false,
                escalates: false,
                exit: ProcessExit::default(),
                timed_out: false,
                error: None,
                monitor: None,
            }),
            finished: watch::Sender::new(false),
            listeners: Listeners::new(),
        });
        let (ended, exit) = oneshot::channel();
        let (read, drained) = oneshot::channel::<()>();
        let (reader, output) = (shared.clone(), process.output);
        // Listeners may start tasks.
        let runtime = tokio::runtime::Handle::current();
        let watching = pty::thread("terminal output", move || {
            let _runtime = runtime.enter();
            reader.read(output);
            drop(read);
        })
        .and_then(|()| {
            let child = process.child;
            pty::thread("terminal process", move || {
                drop(ended.send(pty::wait(child)))
            })
        });
        if let Err(error) = watching {
            kill_process_tree(root, KillSignal::Kill, cfg!(unix));
            return Err(error);
        }
        if let Some(limits) = limits {
            shared.watch_limits(limits);
        }
        let run = shared.clone().run(exit, drained, limit);
        fl_base::task::spawn("terminal", Box::pin(run));
        Ok(Self(shared))
    }
}

fn spawn(
    start: &TerminalStart,
    settings: &TerminalSettings,
    shell: &str,
    limits: Option<&TerminalLimits>,
    size: (u16, u16),
) -> Result<PtyProcess> {
    let cwd = start.cwd.to_string_lossy();
    let (args, mut env) = if start.interactive {
        (
            interactive_shell_args(shell, cfg!(target_os = "macos")),
            build_interactive_environment(&cwd, shell, &start.env),
        )
    } else {
        let allowed = start
            .env_allowlist
            .as_ref()
            .unwrap_or(&settings.env_allowlist);
        (
            shell_args(shell),
            build_environment(&cwd, shell, &start.env, Some(allowed)),
        )
    };
    let mut line = CommandLine::new(shell, args);
    let mut controls = true;
    if let Some(policy) = start.sandbox.as_deref().filter(|policy| policy.enabled) {
        // `bwrap` stays the first process. In a session of its own the shell has the terminal for
        // itself, and Ctrl+C does not reach `bwrap`.
        if cfg!(target_os = "linux")
            && let Some(setsid) = fl_base::env::which("setsid")
        {
            let args = vec!["-c".to_owned(), "-w".to_owned()];
            line = line.launched_by(setsid.to_string_lossy(), args);
            controls = false;
        }
        line = sandbox_command(line, policy, &start.cwd, &detect_sandbox())?;
    }
    if let Some(limits) = limits {
        line = with_resource_limits(line, limits);
    }
    let scope = ProcessScope::new();
    let (name, token) = scope.variable();
    env.insert(name.to_owned(), token.into());
    let process = pty::open(&line, &start.cwd, &env, size, controls)?;
    scope.attach(process.root);
    Ok(process)
}

fn start_failed(message: String) -> Error {
    Error::new(TERMINAL_START_FAILED, message)
}
