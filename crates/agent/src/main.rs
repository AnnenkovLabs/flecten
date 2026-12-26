//! `flecten-agent`: the sidecar behind a window, the daemon and its clients, the command line, and
//! the hosts of scripts and modules.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use fl_app::{SidecarArgs, run_sidecar};
use fl_base::js::{self, JsCommand};
use fl_base::{Error, Result, redact::redact};
use serde_json::json;

/// Each role builds its own runtime, handles its own signals and ends with its own exit code.
fn main() -> ExitCode {
    fl_base::memory::keep_small();
    #[cfg(unix)]
    raise_file_limit();
    if let Ok(program) = std::env::current_exe() {
        fl_daemon::set_runtime_program(program);
    }
    let argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    match argv[..] {
        [] => match SidecarArgs::from_env() {
            Ok(args) => run_sidecar(&args),
            Err(error) => startup_failed(&error),
        },
        ["--module-host", entry, ..] => forward(js::module_host_command(Path::new(entry))),
        ["--script-host", script, ..] => forward(js::script_command(Path::new(script))),
        _ => fl_daemon::run_cli(&argv.iter().map(ToString::to_string).collect::<Vec<_>>()),
    }
}

fn startup_failed(error: &Error) -> ExitCode {
    let line = json!({
        "type": "error",
        "code": "startup_failed",
        "message": redact(&error.message),
    });
    let _ = writeln!(std::io::stdout(), "{line}");
    ExitCode::FAILURE
}

/// Hands the process, with its pipes, over to the JavaScript helper.
fn forward(command: Result<JsCommand>) -> ExitCode {
    let ended = match command {
        Ok(command) => run(&command),
        Err(error) => Err(error),
    };
    ended.unwrap_or_else(|error| {
        let _ = writeln!(std::io::stderr(), "{}", redact(&error.message));
        ExitCode::FAILURE
    })
}

#[cfg(unix)]
fn run(command: &JsCommand) -> Result<ExitCode> {
    use std::os::unix::process::CommandExt;
    Err(std::process::Command::new(&command.program)
        .args(&command.args)
        .exec()
        .into())
}

#[cfg(not(unix))]
fn run(command: &JsCommand) -> Result<ExitCode> {
    let status = std::process::Command::new(&command.program)
        .args(&command.args)
        .status()?;
    Ok(status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
}

/// Many chats, watchers and servers need more open files than a desktop session starts with.
#[cfg(unix)]
fn raise_file_limit() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    // More than this per process is refused by macOS.
    const WANTED: u64 = 10_240;
    let limit = getrlimit(Resource::Nofile);
    let wanted = limit.maximum.map_or(WANTED, |maximum| maximum.min(WANTED));
    if limit.current.is_some_and(|current| current < wanted) {
        let _ = setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(wanted),
                maximum: limit.maximum,
            },
        );
    }
}
