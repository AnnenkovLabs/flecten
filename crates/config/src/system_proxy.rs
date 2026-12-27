//! The proxy of Windows and macOS, kept away from this computer and the local network.

use std::net::IpAddr;

use hyper_util::client::proxy::matcher::Matcher;

/// The proxy for an address; nothing when it is reached directly.
pub type ProxyChoice = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// reqwest takes the proxy of Windows and macOS by itself, with no exception for this computer: a
/// local model, an MCP server or a tunnel would be sent to it. A client that may talk to those
/// takes this choice instead. Nothing where reqwest's own is right: on Linux, and with a proxy from
/// the environment.
pub fn system_proxy() -> Option<ProxyChoice> {
    let from_environment = ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"]
        .iter()
        .flat_map(|name| [(*name).to_owned(), name.to_lowercase()])
        .any(|name| fl_base::env::text(&name).is_some());
    (cfg!(any(windows, target_os = "macos")) && !from_environment)
        .then(|| choice(Matcher::from_system()))
}

fn choice(proxies: Matcher) -> ProxyChoice {
    Box::new(move |address| {
        let url = url::Url::parse(address).ok()?;
        if local(url.host_str()?) {
            return None;
        }
        let found = proxies.intercept(&address.parse().ok()?)?;
        Some(found.uri().to_string())
    })
}

/// This computer, a private network or a name without a domain.
fn local(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match host.parse() {
        Ok(IpAddr::V4(ip)) => {
            let [first, second, ..] = ip.octets();
            // 100.64/10 is where Tailscale lives.
            let shared = first == 100 && (64..128).contains(&second);
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || shared
        }
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        }
        Err(_) => !host.contains('.') || host.ends_with(".local") || host.ends_with(".localhost"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_proxy_is_only_for_addresses_outside() {
        let proxy = "http://proxy.example:8080";
        let choose = choice(Matcher::builder().http(proxy).https(proxy).build());
        for direct in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:1234",
            "http://[::1]:8000",
            "https://192.168.1.20:4318",
            "http://100.101.2.3",
            "http://studio:4318",
            "http://studio.local",
        ] {
            assert_eq!(choose(direct), None, "{direct}");
        }
        for outside in ["https://api.anthropic.com/v1", "http://8.8.8.8"] {
            assert!(
                choose(outside).is_some_and(|found| found.contains("proxy.example")),
                "{outside}"
            );
        }
    }
}
