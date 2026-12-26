//! `flecten-agent host`: runs the daemon, or talks to the one of the profile.

mod commands;
mod flags;
#[cfg_attr(not(unix), path = "no_ipc.rs")]
mod ipc;
mod launcher;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use fl_base::redact::redact;
use fl_base::{Abort, Error, Result, codes};

use self::flags::Flags;

const HELP: &str = "Flecten host: the headless core (flectend) and its command-line clients

Usage:
  flecten host start [--port <n>] [--retain clients|always] [--open <dir>] [--server]
  flecten host clone <git url> [--name <name>]
  flecten host status [--json]
  flecten host remote status|enable|disable|pair|devices|revoke <id>
  flecten host remote computer [--no-code]
  flecten host restart
  flecten host stop
  flecten host send '<command json>' [--cwd <dir>]
  flecten host tail [--cwd <dir>]
  flecten host close [--cwd <dir>]

Options:
  --profile <dir>     Settings profile to serve (default: FLECTEN_PROFILE or ~/.flecten)
  --port <n>          Loopback port for start (default: a free port)
  --retain <mode>     clients: a workspace stops when nobody is attached;
                      always: it keeps working until closed (default for start)
  --server            Run as a Flecten server for linked computers and phones
  --name <name>       Folder name of a cloned server project
  --owned             Stop when the starting process closes stdin (used by the desktop app)
  --open <dir>        Workspace to start together with the host
  --cwd <dir>         Workspace for send, tail and close (default: current directory)
  --projectless       Treat the workspace as a chat without a project
  --json              Machine-readable status
  --no-code           Skip pairing for remote computer";

type Printer = Arc<dyn Fn(&str) + Send + Sync>;

/// What the host commands touch outside themselves.
#[derive(Clone)]
struct HostIo {
    out: Printer,
    err: Printer,
    cwd: PathBuf,
    profile: Option<String>,
    /// Cancelled by a signal, or by the owner closing stdin.
    stop: Abort,
}

impl HostIo {
    fn process() -> Result<Self> {
        Ok(Self {
            out: Arc::new(|text| {
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
            }),
            err: Arc::new(|text| {
                let _ = std::io::stderr().lock().write_all(text.as_bytes());
            }),
            cwd: std::env::current_dir()?,
            profile: fl_base::env::product("PROFILE"),
            stop: Abort::new(),
        })
    }

    fn print(&self, text: impl AsRef<str>) {
        (self.out)(&format!("{}\n", text.as_ref()));
    }

    fn complain(&self, text: impl AsRef<str>) {
        (self.err)(&format!("{}\n", redact(text.as_ref())));
    }
}

fn usage(message: impl Into<String>) -> Error {
    Error::new(codes::INVALID_INPUT, message.into()).with_status(2)
}

/// `flecten-agent host <command>`; `argv` begins after `host`.
pub fn run_host_cli(argv: &[String]) -> ExitCode {
    let io = match HostIo::process() {
        Ok(io) => io,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "{}", error.message);
            return ExitCode::FAILURE;
        }
    };
    match tokio::runtime::Runtime::new() {
        Ok(runtime) => {
            let code = runtime.block_on(run(argv, io));
            // A thread may still wait on stdin.
            runtime.shutdown_background();
            ExitCode::from(code)
        }
        Err(error) => {
            io.complain(error.to_string());
            ExitCode::FAILURE
        }
    }
}

async fn run(argv: &[String], io: HostIo) -> u8 {
    let command = argv.first().map(String::as_str);
    if matches!(command, None | Some("help" | "-h" | "--help")) {
        io.print(HELP);
        return if command.is_none() { 2 } else { 0 };
    }
    let done = async {
        let command = command.unwrap_or_default();
        if command == "serve" && launcher::is_child() {
            return launcher::serve_child(&io).await;
        }
        let flags = Flags::parse(&argv[1..], &io)?;
        match command {
            "start" => launcher::start(flags, &io).await,
            _ => commands::run(command, &flags, &io).await,
        }
    };
    match done.await {
        Ok(code) => code,
        Err(error) => {
            let code = error.status().filter(|status| *status == 2);
            io.complain(&error.message);
            if code.is_some() { 2 } else { 1 }
        }
    }
}
