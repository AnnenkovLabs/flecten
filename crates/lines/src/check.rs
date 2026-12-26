//! The command that decides whether a watch runs at all.

use std::process::Stdio;
use std::time::Duration;

use fl_base::strings::Utf8Decoder;
use fl_base::{Abort, Result, utf16};
use fl_proto_services::lines::LinesCheck;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

const KEPT: usize = 4000;
const DEFAULT_SECONDS: u32 = 30;

/// Ends the shell and what it started when it is dropped, so a time limit leaves nothing behind.
struct Tree(Child);

#[cfg(unix)]
impl Drop for Tree {
    fn drop(&mut self) {
        // The shell leads a group of its own. The group may outlive it.
        let id = self.0.id().and_then(|id| i32::try_from(id).ok());
        if let Some(group) = id.and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
    }
}

#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        if let Some(id) = self.0.id() {
            let _ = std::process::Command::new("taskkill")
                .args(["/T", "/F", "/PID", &id.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn shell(command: &str) -> Command {
    if cfg!(windows) {
        let mut shell = Command::new("powershell");
        shell.args(["-Command", command]);
        return shell;
    }
    let program = std::env::var_os("SHELL").filter(|shell| !shell.is_empty());
    let mut shell = Command::new(program.unwrap_or_else(|| "/bin/sh".into()));
    shell.args(["-lc", command]);
    #[cfg(unix)]
    shell.process_group(0);
    shell
}

/// Runs the command and gives the end of its output; nothing when it failed.
pub(crate) async fn check(input: &LinesCheck, signal: &Abort) -> Result<Option<String>> {
    let seconds = input.timeout_seconds.unwrap_or(DEFAULT_SECONDS);
    let signal = signal.with_timeout(Duration::from_secs(seconds.into()));
    signal.check()?;
    let mut command = shell(&input.command);
    if let Some(cwd) = input.cwd.as_ref().filter(|cwd| !cwd.is_empty()) {
        command.current_dir(cwd);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut tree = Tree(command.spawn()?);
    let Some(mut stdout) = tree.0.stdout.take() else {
        return Ok(None);
    };
    let read = async {
        let mut decoder = Utf8Decoder::new();
        let mut text = String::new();
        let mut chunk = vec![0; 16 * 1024];
        loop {
            let size = stdout.read(&mut chunk).await?;
            text.push_str(&match size {
                0 => decoder.finish(),
                size => decoder.push(&chunk[..size]),
            });
            text = utf16::tail(&text, KEPT).to_owned();
            if size == 0 {
                break;
            }
        }
        let status = tree.0.wait().await?;
        Ok(status.success().then_some(text))
    };
    tokio::select! {
        done = read => done,
        reason = signal.cancelled() => Err(reason),
    }
}
