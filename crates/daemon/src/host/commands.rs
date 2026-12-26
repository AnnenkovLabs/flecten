//! The commands that talk to a running daemon.

use std::time::Duration;

use fl_base::paths::{canonical_path, wait_for_replacement};
use fl_base::{BoxFuture, Error, Result, codes};
use fl_daemon_core::{LocatedDaemon, locate_daemon};
use serde_json::{Value, json};

use super::flags::Flags;
use super::{HostIo, usage};

const STOP_WAIT: Duration = Duration::from_secs(10);
const REMOTE: [&str; 7] = [
    "status", "enable", "disable", "pair", "devices", "revoke", "computer",
];

pub(super) async fn run(command: &str, flags: &Flags, io: &HostIo) -> Result<u8> {
    let known = [
        "status", "remote", "clone", "restart", "stop", "send", "tail", "close",
    ];
    if !known.contains(&command) {
        return Err(usage(format!("Unknown host command: {command}")));
    }
    let Some(daemon) = locate_daemon(&flags.profile).await? else {
        io.complain("flectend is not running for this profile");
        return Ok(1);
    };
    match command {
        "status" => status(&daemon, flags, io).await,
        "remote" => remote(&daemon, flags, io).await,
        "clone" => clone(&daemon, flags, io).await,
        "restart" => restart(&daemon, flags, io).await,
        "stop" => stop(&daemon, flags, io).await,
        "send" => send(&daemon, flags, io).await,
        "tail" => tail(&daemon, flags, io).await,
        _ => close(&daemon, flags, io).await,
    }
}

async fn status(daemon: &LocatedDaemon, flags: &Flags, io: &HostIo) -> Result<u8> {
    let LocatedDaemon {
        client,
        hello,
        record,
    } = daemon;
    let workspaces = client.workspaces().await?;
    if flags.json {
        let mut reply = serde_json::to_value(hello)?;
        reply["url"] = record.url.as_str().into();
        reply["workspaces"] = serde_json::to_value(&workspaces)?;
        io.print(fl_base::json::stringify(&reply));
        return Ok(0);
    }
    io.print(format!(
        "flectend {} (protocol {}) pid {} at {}",
        hello.version, hello.protocol_version, hello.pid, record.url
    ));
    let owned = if hello.owned {
        ", owned by its starter"
    } else {
        ""
    };
    io.print(format!("retain {}{owned}", hello.retain.as_str()));
    if workspaces.is_empty() {
        io.print("no open workspaces");
    }
    for workspace in workspaces {
        let mode = if workspace.projectless {
            " (no project)"
        } else {
            ""
        };
        io.print(format!(
            "{}  {:<8}  clients {}  {}{mode}",
            workspace.id,
            workspace.state.as_str(),
            workspace.clients,
            workspace.cwd
        ));
    }
    Ok(0)
}

async fn clone(daemon: &LocatedDaemon, flags: &Flags, io: &HostIo) -> Result<u8> {
    let url = flags.positional.first().filter(|url| !url.is_empty());
    let Some(url) = url.filter(|_| flags.positional.len() == 1) else {
        return Err(usage("expected clone <git url> [--name <name>]"));
    };
    let mut command = json!({ "type": "server.clone", "url": url });
    if let Some(name) = &flags.name {
        command["name"] = name.as_str().into();
    }
    let body = json!({ "command": command });
    let reply = daemon
        .client
        .call("POST", "/v1/server/command", Some(body))
        .await?;
    let Some(path) = reply["value"]["project"]["path"].as_str() else {
        return Err(Error::invalid("the server sent no project"));
    };
    io.print(path);
    Ok(0)
}

async fn restart(daemon: &LocatedDaemon, flags: &Flags, io: &HostIo) -> Result<u8> {
    if daemon.hello.capabilities.restart != Some(true) {
        return Err(Error::invalid("this host does not support restart"));
    }
    daemon.client.restart().await?;
    let profile = flags.profile.as_path();
    let locate = move || -> BoxFuture<'_, _> {
        Box::pin(async move {
            let found = locate_daemon(profile).await;
            found.ok().flatten().map(|daemon| daemon.record)
        })
    };
    let ready = wait_for_replacement(&daemon.record, &locate, &io.stop).await?;
    io.print(format!("flectend restarted (pid {})", ready.pid));
    Ok(0)
}

async fn stop(daemon: &LocatedDaemon, flags: &Flags, io: &HostIo) -> Result<u8> {
    daemon.client.shutdown().await?;
    let deadline = tokio::time::Instant::now() + STOP_WAIT;
    while tokio::time::Instant::now() < deadline {
        if matches!(locate_daemon(&flags.profile).await, Ok(None) | Err(_)) {
            io.print("flectend stopped");
            return Ok(0);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    io.complain("flectend did not stop in time");
    Ok(1)
}

async fn send(daemon: &LocatedDaemon, flags: &Flags, io: &HostIo) -> Result<u8> {
    let Some(text) = flags.positional.first() else {
        return Err(usage("send needs a command, like '{\"type\":\"status\"}'"));
    };
    let command: Value =
        fl_base::json::from_str(text).map_err(|_| usage("the command is not valid JSON"))?;
    let Value::Object(command) = command else {
        return Err(usage("the command must be a JSON object"));
    };
    let folder = flags.folder(io, flags.cwd.as_deref())?;
    let workspace = daemon.client.open(&folder, flags.projectless).await?;
    let reply = daemon.client.send(&workspace.id, command).await?;
    let ok = reply.get("ok") == Some(&Value::Bool(true));
    io.print(fl_base::json::stringify(&Value::Object(reply)));
    Ok(u8::from(!ok))
}

async fn tail(daemon: &LocatedDaemon, flags: &Flags, io: &HostIo) -> Result<u8> {
    let folder = flags.folder(io, flags.cwd.as_deref())?;
    let workspace = daemon.client.open(&folder, flags.projectless).await?;
    let follow = async {
        let mut events = daemon.client.events(&workspace.id, None).await?;
        while let Some(event) = events.next_event().await? {
            io.print(&event.data);
        }
        Ok::<_, Error>(())
    };
    match fl_base::abortable(Box::pin(follow), &io.stop).await {
        Err(error) if !io.stop.is_aborted() && error.code != codes::CANCELLED => Err(error),
        _ => Ok(0),
    }
}

async fn close(daemon: &LocatedDaemon, flags: &Flags, io: &HostIo) -> Result<u8> {
    let folder = flags.folder(io, flags.cwd.as_deref())?;
    let cwd = canonical_path(std::path::Path::new(&folder))?;
    let cwd = cwd.to_string_lossy();
    let open = daemon.client.workspaces().await?;
    let Some(target) = open.iter().find(|workspace| workspace.cwd == cwd) else {
        io.complain(format!("{cwd} is not open"));
        return Ok(1);
    };
    daemon.client.close(&target.id).await?;
    io.print(format!("closed {}", target.id));
    Ok(0)
}

async fn remote(daemon: &LocatedDaemon, flags: &Flags, io: &HostIo) -> Result<u8> {
    let action = flags.positional.first().map(String::as_str);
    let count = if action == Some("revoke") { 2 } else { 1 };
    let Some(action) = action.filter(|a| REMOTE.contains(a) && flags.positional.len() == count)
    else {
        return Err(usage(
            "expected remote status|enable|disable|pair|devices|revoke <id>|computer",
        ));
    };
    let client = &daemon.client;
    let state = match action {
        "computer" => {
            let found = client.remote_computer(flags.no_code).await?;
            // The computer that asked reads the field also without a code.
            let version = &daemon.hello.version;
            let reply = json!({ "port": found.port, "code": found.code, "version": version });
            io.print(fl_base::json::stringify(&reply));
            return Ok(0);
        }
        "pair" => {
            let pairing = client.pair().await?;
            io.print(&pairing.code);
            for link in &pairing.links {
                io.print(&link.url);
            }
            if let Some(link) = pairing.links.first() {
                io.print(qr(&link.url)?);
            }
            return Ok(0);
        }
        "revoke" => client.revoke(&flags.positional[1]).await?,
        "enable" | "disable" => {
            let patch = json!({ "enabled": action == "enable" });
            client.remote(Some(patch)).await?
        }
        _ => client.remote(None).await?,
    };
    let reply = match action {
        "devices" => serde_json::to_string_pretty(&state.devices)?,
        _ => serde_json::to_string_pretty(&state)?,
    };
    io.print(reply);
    Ok(0)
}

/// A QR code in half blocks, two rows of modules per line, with a margin of one module.
pub(super) fn qr(text: &str) -> Result<String> {
    let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::L)
        .map_err(|error| Error::invalid(error.to_string()))?;
    let width = code.width();
    let modules = code.to_colors();
    let size = width + 2;
    // Past the last row counts as dark, so it prints as nothing.
    let dark = |x: usize, y: usize| {
        if y >= size {
            return true;
        }
        let inside = (1..=width).contains(&x) && (1..=width).contains(&y);
        inside && modules[(y - 1) * width + (x - 1)] == qrcode::Color::Dark
    };
    let lines: Vec<String> = (0..size)
        .step_by(2)
        .map(|y| {
            (0..size)
                .map(|x| match (dark(x, y), dark(x, y + 1)) {
                    (false, false) => '█',
                    (false, true) => '▀',
                    (true, false) => '▄',
                    (true, true) => ' ',
                })
                .collect()
        })
        .collect();
    Ok(lines.join("\n"))
}
