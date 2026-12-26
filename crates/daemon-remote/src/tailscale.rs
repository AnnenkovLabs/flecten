//! `tailscale serve`, which publishes the listener inside the tailnet.

use std::process::Stdio;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, abortable, env};
use fl_proto_services::remote::{
    RemoteRoute, RemoteRouteDetail as Detail, RemoteRouteKind, RemoteRouteStatus as Status,
};
use serde::Deserialize;
use tokio::process::Command;
use tokio::time::timeout;

const COMMAND: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
struct Report {
    #[serde(rename = "BackendState")]
    backend_state: String,
    #[serde(rename = "Self")]
    own: Option<Own>,
}

#[derive(Deserialize)]
struct Own {
    #[serde(rename = "DNSName")]
    dns_name: String,
}

fn tailscale(args: Vec<String>, signal: &Abort) -> BoxFuture<'static, Result<Vec<u8>>> {
    let mut command = Command::new("tailscale");
    command.args(args).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let failed = || Error::internal("tailscale failed");
    let work = async move {
        let output = timeout(COMMAND, command.output())
            .await
            .map_err(|_| failed())??;
        output
            .status
            .success()
            .then_some(output.stdout)
            .ok_or_else(failed)
    };
    abortable(Box::pin(work), signal)
}

pub(crate) fn route(kind: RemoteRouteKind, status: Status, detail: Option<Detail>) -> RemoteRoute {
    RemoteRoute {
        kind,
        status,
        url: None,
        detail,
    }
}

async fn publish(active: bool, url: &str, signal: &Abort) -> Result<RemoteRoute> {
    let kind = RemoteRouteKind::Tailscale;
    let json = tailscale(vec!["status".into(), "--json".into()], signal).await?;
    let report: Report =
        fl_base::json::from_slice(&json).map_err(|_| Error::internal("unknown status"))?;
    let name = report.own.map(|own| own.dns_name).unwrap_or_default();
    if report.backend_state != "Running" || name.is_empty() {
        return Ok(route(kind, Status::Unavailable, Some(Detail::NotLoggedIn)));
    }
    if !active {
        return Ok(route(kind, Status::Off, None));
    }
    let serve = ["serve", "--bg", "--https=8443", url].map(str::to_owned);
    tailscale(serve.to_vec(), signal).await?;
    let name = name.strip_suffix('.').unwrap_or(&name);
    Ok(RemoteRoute {
        url: Some(format!("https://{name}:8443")),
        ..route(kind, Status::On, None)
    })
}

/// The tailnet route; `active` publishes `url` there.
pub(crate) async fn configure(active: bool, url: &str, signal: &Abort) -> RemoteRoute {
    let kind = RemoteRouteKind::Tailscale;
    if env::which("tailscale").is_none() {
        return route(kind, Status::Unavailable, Some(Detail::NotInstalled));
    }
    publish(active, url, signal)
        .await
        .unwrap_or_else(|_| route(kind, Status::Error, Some(Detail::Exited)))
}

/// Takes the publication back.
pub(crate) async fn withdraw(signal: &Abort) {
    let off = ["serve", "--https=8443", "off"].map(str::to_owned);
    let _ = tailscale(off.to_vec(), signal).await;
}
