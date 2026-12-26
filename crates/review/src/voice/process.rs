//! Runs a program without a shell, with bounded output; a stop kills the whole process tree.

use std::ffi::OsStr;
use std::process::Stdio;

use fl_base::{Abort, Error, Result, strings};
use fl_ports::SpeechBackend;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

const MAX_STDOUT: usize = 1_000_000;
const MAX_STDERR: usize = 8192;

pub(super) const PYTHON_ENV: [(&str, &str); 4] = [
    ("PYTHONUNBUFFERED", "1"),
    ("PYTHONUTF8", "1"),
    ("PYTHONIOENCODING", "utf-8"),
    ("HF_HUB_DISABLE_TELEMETRY", "1"),
];

/// Drains a pipe and keeps its first `limit` bytes.
async fn bounded(pipe: Option<impl AsyncRead + Unpin>, limit: usize) -> String {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    if let Some(mut pipe) = pipe {
        while let Ok(read @ 1..) = pipe.read(&mut chunk).await {
            let room = limit.saturating_sub(kept.len()).min(read);
            kept.extend_from_slice(&chunk[..room]);
        }
    }
    strings::lossy(kept)
}

/// The standard output of a command that succeeded. `missing` is the error when it cannot start.
pub(super) async fn run(
    program: &OsStr,
    args: &[&str],
    missing: &str,
    signal: &Abort,
    backend: &dyn SpeechBackend,
) -> Result<String> {
    signal.check()?;
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(PYTHON_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command.spawn().map_err(|_| Error::invalid(missing))?;
    let pid = child.id();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let work = async {
        tokio::join!(
            bounded(stdout, MAX_STDOUT),
            bounded(stderr, MAX_STDERR),
            child.wait()
        )
    };
    tokio::pin!(work);
    let ended = tokio::select! {
        ended = &mut work => ended,
        _ = signal.cancelled() => {
            if let Some(pid) = pid {
                backend.kill_tree(pid);
            }
            work.await
        }
    };
    let (stdout, stderr, status) = ended;
    signal.check()?;
    let status = status.map_err(|error| Error::internal(error.to_string()))?;
    if status.success() {
        return Ok(stdout);
    }
    // pip and venv write plain stderr; the worker reports its errors as JSON.
    let reported = fl_base::json::parse(&stdout)
        .ok()
        .and_then(|value| value["error"].as_str().map(str::to_owned));
    let message = reported.unwrap_or_else(|| strings::trim(&stderr).to_owned());
    Err(Error::invalid(if message.is_empty() {
        "The speech engine exited with an error.".to_owned()
    } else {
        message
    }))
}
