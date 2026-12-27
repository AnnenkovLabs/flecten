//! Another computer over SSH: setting Flecten up there, and a tunnel to it.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Result};
use fl_proto_services::computers::{ComputerErrorCode, ComputerStep};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};

use crate::util::{refusal, tail};

mod tunnel;
pub use tunnel::{SshTunnel, open_tunnel};

mod told;
use told::Told;

/// The script that runs on the other computer.
const SCRIPT: &str = include_str!("../../../install/computer.sh");
const OPTIONS: [&str; 9] = [
    "-T",
    "-o",
    "BatchMode=yes",
    "-o",
    "ConnectTimeout=10",
    "-o",
    "ServerAliveInterval=15",
    "-o",
    "ServerAliveCountMax=3",
];
const PREPARE: Duration = Duration::from_secs(40);
const INSTALL: Duration = Duration::from_secs(600);
const TUNNEL: Duration = Duration::from_secs(20);
/// A helper of `ssh` may keep a pipe open, so it is read this long after the exit.
const DRAIN: Duration = Duration::from_secs(1);

/// The environment `ssh` runs with.
pub type SshEnv = Arc<HashMap<OsString, OsString>>;

/// What the other computer answered to be reached.
#[derive(Debug, Clone, PartialEq)]
pub struct SshReady {
    pub port: u16,
    pub code: Option<String>,
}

fn failure(reason: ComputerErrorCode, detail: &str) -> fl_base::Error {
    let message = tail(redact(detail).trim(), 300).to_owned();
    let message = if message.is_empty() {
        format!("SSH failed: {}", reason.as_str())
    } else {
        message
    };
    refusal(reason, message)
}

// The only place where text is read: `ssh` exits with 255 for every failure of its own and says
// which one only on stderr, in these fixed English messages.
fn ssh_failure(stderr: &str) -> ComputerErrorCode {
    if stderr.contains("Host key verification failed") {
        ComputerErrorCode::SshHostKey
    } else if stderr.contains("Permission denied") {
        ComputerErrorCode::SshLogin
    } else {
        ComputerErrorCode::SshUnreachable
    }
}

/// One argument for `ssh`: no option, no whitespace, no control characters.
fn is_destination(host: &str) -> bool {
    !host.is_empty()
        && fl_base::utf16::len(host) <= 255
        && !host.starts_with('-')
        && host.chars().all(|c| {
            c > ' ' && !('\u{7f}'..='\u{9f}').contains(&c) && !fl_base::strings::is_space(c)
        })
}

/// Windows spells the name `Path`, and a map of our own does not know that the case is the same.
fn search_path(env: &SshEnv) -> &OsStr {
    let path = env
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"));
    path.map_or(OsStr::new(""), |(_, value)| value)
}

fn start(
    host: &str,
    options: &[&str],
    command: &[&str],
    env: &SshEnv,
    stdin: Stdio,
) -> Result<Child> {
    if !is_destination(host) {
        return Err(failure(
            ComputerErrorCode::BadAddress,
            "not an SSH destination",
        ));
    }
    let missing = || {
        failure(
            ComputerErrorCode::SshClient,
            "ssh is not installed on this computer",
        )
    };
    let ssh = fl_base::env::which_in("ssh", search_path(env)).ok_or_else(missing)?;
    let mut child = Command::new(ssh);
    child
        .args(OPTIONS)
        .args(options)
        .arg("--")
        .arg(host)
        .args(command)
        .env_clear()
        .envs(env.iter())
        .env("LC_ALL", "C")
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    child.creation_flags(0x0800_0000);
    #[cfg(target_os = "linux")]
    // SAFETY: prctl is safe to call between fork and exec.
    unsafe {
        child.pre_exec(|| {
            rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))
                .map_err(std::io::Error::from)
        });
    }
    child.spawn().map_err(|error| {
        failure(
            ComputerErrorCode::SshClient,
            &format!("cannot run ssh: {error}"),
        )
    })
}

async fn drain(stream: Option<impl AsyncRead + Unpin>, mut take: impl FnMut(&str)) {
    let Some(mut stream) = stream else { return };
    let mut decoder = fl_base::strings::Utf8Decoder::default();
    let mut buffer = [0; 4096];
    while let Ok(read @ 1..) = stream.read(&mut buffer).await {
        take(&decoder.push(&buffer[..read]));
    }
}

/// Waits for the process while `read` consumes its pipes.
async fn finish(child: &mut Child, read: impl Future<Output = ()>) -> Option<i32> {
    tokio::pin!(read);
    let mut drained = false;
    let status = loop {
        tokio::select! {
            () = &mut read, if !drained => drained = true,
            status = child.wait() => break status,
        }
    };
    if !drained {
        let _ = timeout(DRAIN, read).await;
    }
    status.ok().and_then(|status| status.code())
}

/// How to prepare a computer.
pub struct SshRequest {
    pub host: String,
    pub install: bool,
    /// Ask for a pairing code.
    pub pair: bool,
    pub step: Box<dyn Fn(ComputerStep) + Send + Sync>,
    pub signal: Abort,
    pub env: SshEnv,
}

/// Finds or installs Flecten on the host, starts it and asks it for a port and a pairing code.
pub fn prepare_ssh(request: SshRequest) -> BoxFuture<'static, Result<SshReady>> {
    Box::pin(async move {
        let SshRequest {
            host,
            install,
            pair,
            step,
            signal,
            env,
        } = request;
        step(ComputerStep::Connecting);
        signal.check()?;
        let limit = Abort::timeout(if install { INSTALL } else { PREPARE });
        let flags = |on: bool| if on { "1" } else { "0" };
        let command = [
            "sh",
            "-s",
            "--",
            env!("CARGO_PKG_VERSION"),
            flags(install),
            flags(pair),
        ];
        let mut child = start(&host, &[], &command, &env, Stdio::piped())?;
        if let Some(mut stdin) = child.stdin.take() {
            fl_base::task::spawn(
                "ssh script",
                Box::pin(async move {
                    let _ = stdin.write_all(SCRIPT.as_bytes()).await;
                    let _ = stdin.shutdown().await;
                }),
            );
        }
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let mut told = Told::default();
        let mut errors = String::new();
        let status = {
            let read = async {
                tokio::join!(
                    drain(stdout, |text| told.take(text, &*step)),
                    drain(stderr, |text| {
                        errors.push_str(text);
                        errors = tail(&errors, 4096).to_owned();
                    }),
                );
            };
            let stop = Abort::any(&[signal.clone(), limit.clone()]);
            tokio::select! {
                status = finish(&mut child, read) => status,
                _ = stop.cancelled() => None,
            }
        };
        drop(child);
        signal.check()?;
        if status == Some(0)
            && let Some(ready) = told.ready
        {
            return Ok(ready);
        }
        if limit.is_aborted() {
            return Err(failure(
                ComputerErrorCode::SshUnreachable,
                "the computer did not finish in time",
            ));
        }
        if status == Some(255) {
            return Err(failure(ssh_failure(&errors), &errors));
        }
        // Without a single step there is no POSIX shell on the other side to run the script.
        let otherwise = if told.began {
            ComputerErrorCode::SshStart
        } else {
            ComputerErrorCode::SshUnsupported
        };
        Err(failure(told.refused.unwrap_or(otherwise), &errors))
    })
}
