//! The process that runs the daemon. The first one keeps the terminal or the pipe of its starter;
//! after a requested restart it becomes a launcher, and every new daemon is its direct child.

use std::io::BufRead;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{Abort, Error, Result, task};
use fl_daemon_core::{OpenWorkspace, Retention, runtime_command, wire};
use fl_exec::{Parent, ProcessExit};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;

use super::HostIo;
use super::flags::Flags;
use super::ipc::Channel;
use crate::daemon::{DaemonOptions, start_daemon};

const PLAN_WAIT: Duration = Duration::from_secs(10);
const KILL_WAIT: Duration = Duration::from_secs(10);

/// Only launch options and folder identities cross the parent pipe, never credentials or commands.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Plan {
    pub profile: String,
    pub owned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub service: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub server: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retain: Option<Retention>,
    pub workspaces: Vec<OpenWorkspace>,
}

fn stop_on_signal(stop: &Abort) {
    let stop = stop.clone();
    task::spawn(
        "signals",
        Box::pin(async move {
            #[cfg(unix)]
            {
                use tokio::signal::unix::{SignalKind, signal};
                let (Ok(mut interrupt), Ok(mut terminate)) = (
                    signal(SignalKind::interrupt()),
                    signal(SignalKind::terminate()),
                ) else {
                    return;
                };
                tokio::select! {
                    _ = interrupt.recv() => {}
                    _ = terminate.recv() => {}
                }
            }
            #[cfg(not(unix))]
            if tokio::signal::ctrl_c().await.is_err() {
                return;
            }
            stop.cancel();
        }),
    );
}

/// The owner holds the other end of stdin: when it goes away, so does the daemon, at once if the
/// owner crashed. The first line goes to `first`, when a plan is expected there.
fn watch_stdin(stop: &Abort, first: Option<oneshot::Sender<String>>) {
    let stop = stop.clone();
    let parent = Parent::current();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        if let Some(first) = first {
            let mut line = String::new();
            if input.read_line(&mut line).is_ok_and(|read| read > 0) {
                let _ = first.send(line);
            }
        }
        let _ = std::io::copy(&mut input, &mut std::io::sink());
        parent.end_if_it_died();
        stop.cancel();
    });
}

/// Runs one daemon until it stops or `stop` asks; returns the folders to carry to the next one.
async fn serve(plan: Plan, io: &HostIo, managed: bool) -> Result<Option<Vec<OpenWorkspace>>> {
    let restart: Arc<Mutex<Option<Vec<OpenWorkspace>>>> = Arc::default();
    let mut options = DaemonOptions::new(plan.profile.clone().into());
    options.owned = plan.owned;
    options.service = plan.service;
    options.server = plan.server;
    options.port = plan.port.unwrap_or(0);
    options.retain = plan.retain;
    let err = Arc::clone(&io.err);
    options.log = Arc::new(move |line| err(&format!("{}\n", redact(line))));
    let asked = Arc::clone(&restart);
    options.on_restart = Some(Arc::new(move |folders| {
        *asked.lock().unwrap_or_else(PoisonError::into_inner) = Some(folders);
    }));
    // The channel of a starter is not for what the daemon runs: a `node` there would take it over.
    options.env.remove(std::ffi::OsStr::new("NODE_CHANNEL_FD"));
    options
        .env
        .remove(std::ffi::OsStr::new("NODE_CHANNEL_SERIALIZATION_MODE"));
    let daemon = start_daemon(options).await?;
    for folder in &plan.workspaces {
        if let Err(error) = daemon.open(folder) {
            io.complain(&error.message);
        }
    }
    if !managed {
        let ready = wire::daemon_ready(&daemon.record.url, &plan.profile);
        io.print(wire::line(ready));
    }
    tokio::select! {
        () = daemon.stopped() => {}
        _ = io.stop.cancelled() => {}
    }
    daemon.stop().await;
    Ok(restart
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take())
}

pub(super) async fn start(flags: Flags, io: &HostIo) -> Result<u8> {
    let workspaces = match &flags.open {
        None => Vec::new(),
        Some(open) => vec![OpenWorkspace {
            cwd: flags.folder(io, Some(open))?,
            projectless: Some(flags.projectless),
            location: None,
        }],
    };
    let plan = Plan {
        profile: flags.profile.to_string_lossy().into_owned(),
        owned: flags.owned,
        service: flags.service,
        server: flags.server,
        port: flags.port,
        retain: flags.retain,
        workspaces,
    };
    if plan.service {
        // Exit 0: the unit restarts only a failure.
        match fl_daemon_remote::retire_orphaned_service(flags.profile.clone()).await {
            Ok(true) => {
                io.complain("the app of this service was removed; it no longer starts at login");
                return Ok(0);
            }
            Ok(false) => {}
            Err(error) => io.complain(&error.message),
        }
    }
    stop_on_signal(&io.stop);
    if plan.owned {
        watch_stdin(&io.stop, None);
    }
    let mut next = serve(plan.clone(), io, false).await?;
    while let Some(workspaces) = next.take() {
        if io.stop.is_aborted() {
            break;
        }
        let plan = Plan {
            workspaces,
            ..plan.clone()
        };
        let (code, restart) = replacement(&plan, &io.stop).await?;
        if code != 0 {
            return Ok(code);
        }
        next = restart;
    }
    Ok(0)
}

/// Runs the next daemon as a child, which may be another version of the executable.
async fn replacement(plan: &Plan, stop: &Abort) -> Result<(u8, Option<Vec<OpenWorkspace>>)> {
    let program = runtime_command()?;
    let Some((program, rest)) = program.split_first() else {
        return Err(Error::internal("no program to start"));
    };
    let mut command = Command::new(program);
    command
        .args(rest)
        .args(["host", "serve"])
        .env_remove("NODE_CHANNEL_FD")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let offered = Channel::offer(&mut command)?;
    let mut child = command.spawn()?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(Error::internal("the next host has no pipes"));
    };
    // A child that died reports through its exit code, so a plan that stays unread is no error.
    let mut channel = None;
    // The end of the child is closed here, so that its death ends the channel.
    if let Some(mut ours) = offered.map(|(ours, _)| ours) {
        let _ = ours.send(&serde_json::to_value(plan)?).await;
        channel = Some(ours);
    } else {
        let line = format!("{}\n", serde_json::to_string(plan)?);
        let _ = stdin.write_all(line.as_bytes()).await;
    }
    let reply = task::detached(
        "restart plan",
        Box::pin(async move {
            let mut restart = None;
            if let Some(channel) = &mut channel {
                while let Some(message) = channel.receive().await {
                    restart = fl_base::json::from_value(message).ok().or(restart);
                }
                return Ok(restart);
            }
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                restart = fl_base::json::from_str(&line).ok().or(restart);
            }
            Ok(restart)
        }),
    );
    let status = tokio::select! {
        status = child.wait() => status?,
        _ = stop.cancelled() => {
            drop(stdin);
            match tokio::time::timeout(KILL_WAIT, child.wait()).await {
                Ok(status) => status?,
                Err(_) => {
                    child.kill().await?;
                    child.wait().await?
                }
            }
        }
    };
    // A starter reads 128 and the number of the signal that ended the daemon.
    let code = ProcessExit::from(status).code;
    let code = code.and_then(|code| u8::try_from(code).ok());
    Ok((code.unwrap_or(1), reply.await.unwrap_or_default()))
}

/// Whether a starter waits to hand this process its launch plan.
pub(super) fn is_child() -> bool {
    use std::io::IsTerminal;
    std::env::var_os("NODE_CHANNEL_FD").is_some() || !std::io::stdin().is_terminal()
}

/// A new executable receives the launch plan from its starter, not from the HTTP caller.
pub(super) async fn serve_child(io: &HostIo) -> Result<u8> {
    stop_on_signal(&io.stop);
    let mut channel = Channel::inherited()?;
    let (sender, first) = oneshot::channel();
    watch_stdin(&io.stop, channel.is_none().then_some(sender));
    let input = tokio::time::timeout(PLAN_WAIT, async {
        match &mut channel {
            Some(channel) => channel.receive().await,
            None => first
                .await
                .ok()
                .and_then(|line| fl_base::json::from_str(&line).ok()),
        }
    })
    .await
    .ok()
    .flatten();
    let plan = input
        .and_then(|value| fl_base::json::from_value::<Plan>(value).ok())
        .filter(|plan| !plan.profile.is_empty())
        .ok_or_else(|| Error::invalid("missing host launch plan"))?;
    let restart = serve(plan, io, true).await?;
    if let Some(folders) = restart.filter(|_| !io.stop.is_aborted()) {
        match &mut channel {
            Some(channel) => channel.send(&serde_json::to_value(&folders)?).await?,
            None => io.print(serde_json::to_string(&folders)?),
        }
    }
    Ok(0)
}
