//! HTTP clients of the two tools.

use std::collections::HashMap;
use std::error::Error as StdError;
use std::net::SocketAddr;
use std::sync::{LazyLock, Mutex, Once, PoisonError};
use std::time::Duration;

use fl_base::error::Retry;
use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder, NoProxy, Proxy, Response, StatusCode};

pub(crate) const USER_AGENT: &str = "Mozilla/5.0 (compatible; flecten/0.1)";

fn builder() -> ClientBuilder {
    static TLS: Once = Once::new();
    TLS.call_once(|| {
        // rustls marks ring as old for lacking post-quantum key exchange.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        // An error means that another part of the program was first.
        let _ = provider.install_default();
    });
    Client::builder().user_agent(USER_AGENT)
}

/// Follows no redirect, so that each target is checked first.
pub(crate) fn page_client(pinned: Option<&(String, Vec<SocketAddr>)>) -> Result<Client, String> {
    static SHARED: LazyLock<Result<Client, String>> =
        LazyLock::new(|| builder().redirect(Policy::none()).build().map_err(describe));
    match pinned {
        // The connection goes to the addresses that were checked, not to a second answer of DNS.
        Some((host, addresses)) => builder()
            .redirect(Policy::none())
            .resolve_to_addrs(host, addresses)
            .build()
            .map_err(describe),
        None => SHARED.clone(),
    }
}

/// Follows redirects only on the same host: a provider's key and the network rules hold for it.
pub(crate) fn search_client(proxy: Option<&str>) -> Result<Client, String> {
    static CLIENTS: LazyLock<Mutex<HashMap<String, Client>>> = LazyLock::new(Mutex::default);
    let proxy = proxy.map(str::trim).unwrap_or_default();
    let mut clients = CLIENTS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(client) = clients.get(proxy) {
        return Ok(client.clone());
    }
    let same_host = Policy::custom(|attempt| {
        let next = attempt.url();
        let stays = attempt.previous().last().is_some_and(|last| {
            last.host_str() == next.host_str()
                && (last.scheme() == next.scheme() || next.scheme() == "https")
        });
        if stays && attempt.previous().len() < 20 {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    let mut client = builder().redirect(same_host);
    if !proxy.is_empty() {
        let proxy = Proxy::all(proxy).map_err(describe)?;
        client = client.proxy(proxy.no_proxy(NoProxy::from_env()));
    }
    let client = client.build().map_err(describe)?;
    clients.insert(proxy.to_owned(), client.clone());
    Ok(client)
}

/// Whether a refused request is worth repeating: after a 429 or a failure of the server, once the
/// wait it names is over. A long wait, or one named as a date, is not sat out.
pub(crate) fn retry_after(status: StatusCode, headers: &HeaderMap) -> Retry {
    if status != StatusCode::TOO_MANY_REQUESTS && !status.is_server_error() {
        return Retry::default();
    }
    let Some(value) = headers.get(RETRY_AFTER) else {
        return Retry {
            allowed: true,
            after: None,
        };
    };
    let seconds = value.to_str().ok().and_then(|value| value.parse().ok());
    let after = seconds.map(Duration::from_secs);
    let after = after.filter(|after| *after <= Duration::from_secs(10));
    Retry {
        allowed: after.is_some(),
        after,
    }
}

/// The body up to `max` bytes, and whether there was more.
pub(crate) async fn read_capped(
    mut response: Response,
    max: usize,
) -> Result<(Vec<u8>, bool), String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(describe)? {
        let room = max - bytes.len();
        if chunk.len() > room {
            bytes.extend_from_slice(&chunk[..room]);
            return Ok((bytes, true));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((bytes, false))
}

/// The innermost cause, without the address, which can hold a key in its query.
pub(crate) fn describe(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut cause: &dyn StdError = &error;
    while let Some(inner) = cause.source() {
        cause = inner;
    }
    cause.to_string()
}
