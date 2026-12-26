//! Addresses of computers and pairing with them.

use std::net::IpAddr;
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Result};
use fl_daemon_core::{Problem, ProblemCode};
use fl_proto_services::computers::ComputerErrorCode;
use fl_proto_services::remote::REMOTE_COOKIE;
use serde_json::json;
use url::Url;

use crate::http::{self, Failed};
use crate::util::{computer_name, refusal};

/// The time a computer has to answer a request.
pub const PEER_TIMEOUT: Duration = Duration::from_secs(15);
const REVOKE_TIMEOUT: Duration = Duration::from_secs(5);

fn ip(host: &str) -> Option<IpAddr> {
    host.parse().ok()
}

pub(crate) fn is_loopback(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// A network only its own members reach, the tailnet ranges included.
pub(crate) fn is_private(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || v6.to_ipv4_mapped().is_some_and(|v4| is_private(v4.into()))
        }
    }
}

/// A name that only a local network resolves.
pub(crate) fn is_local_name(host: &str) -> bool {
    host.ends_with(".local") || !host.contains('.')
}

pub(crate) struct PeerAddress {
    pub(crate) origin: String,
    /// Host with a port that is not the usual one.
    pub(crate) host: String,
    /// Host without port and brackets.
    pub(crate) name: String,
    pub(crate) secure: bool,
    /// From a pairing link.
    pub(crate) code: Option<String>,
}

/// An origin, or a whole pairing link. Plain http is accepted only inside a local network.
pub(crate) fn peer_address(input: &str) -> Result<PeerAddress> {
    let bad = || {
        refusal(
            ComputerErrorCode::BadAddress,
            "Use the https address, or one of the local network.",
        )
    };
    let url = Url::parse(input.trim()).map_err(|_| bad())?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return Err(bad());
    }
    let shown = url.host_str().ok_or_else(bad)?;
    let name = shown
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let address = ip(&name);
    let near = name == "localhost" || address.is_some_and(is_loopback);
    let inside = address.map_or_else(|| is_local_name(&name), is_private);
    let secure = url.scheme() == "https" || near;
    if !secure && !inside {
        return Err(bad());
    }
    let host = match url.port() {
        Some(port) => format!("{shown}:{port}"),
        None => shown.to_owned(),
    };
    let code = url.fragment().and_then(|fragment| {
        url::form_urlencoded::parse(fragment.as_bytes())
            .find(|(key, _)| key == "code")
            .map(|(_, value)| value.into_owned())
    });
    Ok(PeerAddress {
        origin: url.origin().ascii_serialization(),
        host,
        name,
        secure,
        code,
    })
}

/// The headers that authenticate a request of this computer at another one.
pub(crate) fn device_headers(origin: &str, secret: &str) -> [(&'static str, String); 2] {
    [
        ("cookie", format!("{REMOTE_COOKIE}={secret}")),
        ("origin", origin.to_owned()),
    ]
}

pub(crate) fn unreachable(failed: &Failed, message: &str) -> fl_base::Error {
    let code = if failed.tls {
        ComputerErrorCode::Tls
    } else {
        ComputerErrorCode::Unreachable
    };
    refusal(code, message)
}

pub(crate) struct Device {
    pub(crate) device_id: String,
    /// `<deviceId>.<key>`.
    pub(crate) secret: String,
}

/// Trades a pairing code for the id and `<deviceId>.<key>` secret of a new computer device.
pub fn pair_code(origin: String, code: String) -> BoxFuture<'static, Result<(String, String)>> {
    Box::pin(async move {
        let device = exchange_code(&origin, &code, &Abort::new()).await?;
        Ok((device.device_id, device.secret))
    })
}

/// Trades a pairing code for the secret of a new computer device.
pub(crate) async fn exchange_code(origin: &str, code: &str, signal: &Abort) -> Result<Device> {
    let signal = signal.with_timeout(PEER_TIMEOUT);
    let request = http::client()?
        .post(format!("{origin}/api/pair"))
        .header("content-type", "application/json")
        .header("origin", origin)
        .body(json!({ "code": code, "label": computer_name(), "kind": "computer" }).to_string());
    let response = http::send(request, &signal)
        .await
        .map_err(|failed| unreachable(&failed, "The server cannot be reached."))?;
    if !response.status().is_success() {
        let body = http::json(response, &signal).await.ok();
        // Anything that is not a problem answer of Flecten comes from another or an older server.
        let problem = body
            .and_then(|value| Problem::parse(value).ok())
            .ok_or_else(|| {
                refusal(
                    ComputerErrorCode::Version,
                    "This is not a compatible Flecten server.",
                )
            })?;
        return Err(if problem.code == ProblemCode::InvalidPairing {
            refusal(
                ComputerErrorCode::BadCode,
                "The server did not accept the pairing code.",
            )
        } else {
            refusal(
                ComputerErrorCode::Refused,
                redact(&problem.detail).into_owned(),
            )
        });
    }
    let prefix = format!("{REMOTE_COOKIE}=");
    let secret = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|cookie| cookie.split(';').next()?.strip_prefix(&prefix))
        .map(str::to_owned);
    let device = secret.and_then(|secret| {
        let dot = secret.find('.').filter(|dot| *dot > 0)?;
        Some(Device {
            device_id: secret[..dot].to_owned(),
            secret,
        })
    });
    device.ok_or_else(|| {
        refusal(
            ComputerErrorCode::Version,
            "The server sent no device secret.",
        )
    })
}

/// Whom this daemon is already connected to.
pub(crate) struct Taken {
    pub(crate) own: String,
    pub(crate) others: Vec<String>,
}

/// Pairs, then makes sure the address leads to a computer not yet connected. The device just made
/// there is removed again when it does not.
pub(crate) async fn pair_at(
    origin: &str,
    code: &str,
    taken: &Taken,
    signal: &Abort,
) -> Result<Device> {
    let device = exchange_code(origin, code, signal).await?;
    if let Err(error) = check(origin, &device.secret, taken, signal).await {
        revoke_device(origin, &device.device_id, &device.secret).await;
        return Err(error);
    }
    Ok(device)
}

async fn check(origin: &str, secret: &str, taken: &Taken, signal: &Abort) -> Result<()> {
    let signal = signal.with_timeout(PEER_TIMEOUT);
    let mut request = http::client()?.get(format!("{origin}/api/session"));
    for (name, value) in device_headers(origin, secret) {
        request = request.header(name, value);
    }
    let response = http::send(request, &signal)
        .await
        .map_err(|failed| unreachable(&failed, "The computer cannot be reached."))?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err(refusal(
            ComputerErrorCode::Refused,
            format!("The computer answered {status}."),
        ));
    }
    let session = http::json(response, &signal).await?;
    let epoch = session["daemon"]["epoch"].as_str().ok_or_else(|| {
        refusal(
            ComputerErrorCode::Version,
            "This is not a Flecten computer.",
        )
    })?;
    if epoch == taken.own {
        return Err(refusal(
            ComputerErrorCode::SelfAddress,
            "This address leads back to this computer.",
        ));
    }
    if taken.others.iter().any(|other| other == epoch) {
        return Err(refusal(
            ComputerErrorCode::Known,
            "This computer is already in the list.",
        ));
    }
    Ok(())
}

/// Best effort: the other side drops the device whose secret this is.
pub(crate) async fn revoke_device(origin: &str, device_id: &str, secret: &str) {
    let Ok(client) = http::client() else { return };
    let id = fl_base::strings::encode_uri_component(device_id);
    let mut request = client.delete(format!("{origin}/api/devices/{id}"));
    for (name, value) in device_headers(origin, secret) {
        request = request.header(name, value);
    }
    let _ = http::send(request, &Abort::timeout(REVOKE_TIMEOUT)).await;
}
