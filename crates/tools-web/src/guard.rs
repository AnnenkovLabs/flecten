//! Which addresses `web_fetch` may reach.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use fl_ports::SandboxPolicy;
use serde_json::json;
use url::Url;

use crate::fetch::Failure;

fn private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    matches!(a, 0 | 10 | 127 | 224..)
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 100 && (64..=127).contains(&b))
}

pub(crate) fn private_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => private_v4(ip),
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return private_v4(mapped);
            }
            let parts = ip.segments();
            let inner = |high: u16, low: u16| {
                let ([a, b], [c, d]) = (high.to_be_bytes(), low.to_be_bytes());
                private_v4(Ipv4Addr::new(a, b, c, d))
            };
            let head = parts[0];
            ip.is_unspecified()
                || ip.is_loopback()
                || head & 0xfe00 == 0xfc00
                // An IPv4 address inside NAT64, also a network's own, and inside 6to4.
                || (parts[..6] == [0x64, 0xff9b, 0, 0, 0, 0] && inner(parts[6], parts[7]))
                || parts[..3] == [0x64, 0xff9b, 1]
                || (head == 0x2002 && inner(parts[1], parts[2]))
                || head & 0xffc0 == 0xfe80
                || head & 0xff00 == 0xff00
        }
    }
}

/// A target that may be fetched, with the checked addresses of its host name.
pub(crate) struct Target {
    pub url: Url,
    pub pinned: Option<(String, Vec<SocketAddr>)>,
}

fn blocked(message: String) -> Failure {
    Failure::new(message, json!({ "errorKind": "sandbox" }))
}

/// Private addresses are open only to the first address of a session without a sandbox: that one
/// was asked for, a redirect was not.
pub(crate) async fn check_target(
    url: &str,
    sandbox: Option<&dyn SandboxPolicy>,
    hop: usize,
) -> Result<Target, Failure> {
    let invalid = |message| Failure::new(message, json!({ "errorKind": "invalid_args" }));
    let parsed = Url::parse(url).map_err(|_| invalid(format!("Invalid URL: {url}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(invalid(format!(
            "Unsupported URL protocol: {}:",
            parsed.scheme()
        )));
    }
    let hostname = parsed.host_str().unwrap_or_default().to_owned();
    if let Some(sandbox) = sandbox {
        let decision = sandbox.check_network(&hostname);
        if !decision.allowed {
            let reason = decision.reason;
            return Err(blocked(format!(
                "Network access denied for \"{hostname}\": {reason}"
            )));
        }
    }
    let open = Target {
        url: parsed,
        pinned: None,
    };
    if sandbox.is_none() && hop == 0 {
        return Ok(open);
    }
    let host = hostname
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return Err(blocked(format!("Blocked local hostname: {hostname}")));
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if private_address(ip) {
            return Err(blocked(format!("Blocked private or local address: {host}")));
        }
        return Ok(open);
    }
    let port = open.url.port_or_known_default().unwrap_or(80);
    let found = tokio::net::lookup_host((host.as_str(), port)).await;
    let addresses: Vec<SocketAddr> = match found.map(Iterator::collect) {
        Ok(addresses) => addresses,
        // Behind a proxy a computer often resolves no outside names: the proxy does it.
        Err(_) if has_proxy() => return Ok(open),
        Err(error) => {
            return Err(Failure::new(
                format!("Could not resolve \"{hostname}\": {error}"),
                json!({ "errorKind": "network" }),
            ));
        }
    };
    if let Some(address) = addresses
        .iter()
        .find(|address| private_address(address.ip()))
    {
        let ip = address.ip();
        return Err(blocked(format!(
            "Blocked private or local address: {ip} ({hostname})"
        )));
    }
    Ok(Target {
        pinned: Some((host, addresses)),
        ..open
    })
}

fn has_proxy() -> bool {
    ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"]
        .iter()
        .flat_map(|name| [(*name).to_owned(), name.to_lowercase()])
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_and_private_ranges_are_private() {
        let private = [
            "0.0.0.0",
            "10.1.2.3",
            "127.0.0.1",
            "169.254.169.254",
            "172.31.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "224.0.0.1",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:a00:1",
            "fc00::1",
            "fe80::1",
            "ff02::1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::1",
            "2002:7f00:1::",
        ];
        let public = [
            "8.8.8.8",
            "172.32.0.1",
            "100.128.0.1",
            "2606:4700::1",
            "64:ff9b::808:808",
            "2002:808:808::1",
            "::ffff:8.8.8.8",
        ];
        for ip in private {
            assert!(private_address(ip.parse().expect("an address")), "{ip}");
        }
        for ip in public {
            assert!(!private_address(ip.parse().expect("an address")), "{ip}");
        }
    }
}
