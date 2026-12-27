//! One HTTP client per kind of connection, kept for the life of the process: its connections stay
//! open between requests.

use std::collections::HashMap;
use std::error::Error as StdError;
use std::sync::{LazyLock, Mutex, Once, PoisonError};

use fl_base::Result;
use fl_base::strings::trim;
use reqwest::redirect::Policy;
use reqwest::{Client, NoProxy, Proxy, Url};

use super::invalid;
use crate::error::TransportReason;

/// What the harness calls itself to servers.
pub const USER_AGENT: &str = concat!("flecten/", env!("CARGO_PKG_VERSION"));

const MAX_REDIRECTS: usize = 20;

/// What to do when a server points to another address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Redirect {
    #[default]
    Follow,
    /// The redirect itself is the answer.
    Manual,
    /// The request fails, so credentials never reach another address.
    Refuse,
    /// Followed on the same host and port; to another one the request fails. `x-api-key` and
    /// `x-goog-api-key` are not dropped on the way as `authorization` is.
    SameHost,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ClientSettings {
    /// Without one the proxy variables of the environment apply, then the system's.
    pub proxy: Option<String>,
    pub redirect: Redirect,
}

static CLIENTS: LazyLock<Mutex<HashMap<ClientSettings, Client>>> = LazyLock::new(Mutex::default);

/// The client for these settings. It is made at its first use, which loads the certificates.
pub fn http_client(settings: &ClientSettings) -> Result<Client> {
    let mut clients = CLIENTS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(client) = clients.get(settings) {
        return Ok(client.clone());
    }
    let client = build(settings).map_err(|error| {
        invalid(
            format!("Cannot set up HTTP: {}", describe(error)),
            TransportReason::Network,
        )
    })?;
    clients.insert(settings.clone(), client.clone());
    Ok(client)
}

fn build(settings: &ClientSettings) -> reqwest::Result<Client> {
    install_tls();
    let policy = match settings.redirect {
        Redirect::Follow => Policy::limited(MAX_REDIRECTS),
        Redirect::Manual => Policy::none(),
        Redirect::Refuse => Policy::custom(|attempt| attempt.error("unexpected redirect")),
        Redirect::SameHost => Policy::custom(|attempt| {
            let (from, to) = (&attempt.previous()[0], attempt.url());
            let downgrades = from.scheme() == "https" && to.scheme() != "https";
            if from.host_str() != to.host_str() || from.port() != to.port() || downgrades {
                attempt.error("the server redirected to another host")
            } else if attempt.previous().len() > MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else {
                attempt.follow()
            }
        }),
    };
    let mut client = Client::builder().user_agent(USER_AGENT).redirect(policy);
    if let Some(proxy) = &settings.proxy {
        client = client.proxy(Proxy::all(proxy)?.no_proxy(NoProxy::from_env()));
    } else if let Some(choose) = fl_config::system_proxy() {
        client = client.proxy(Proxy::custom(move |url| choose(url.as_str())));
    }
    client.build()
}

/// The program is built with one implementation of TLS, and every client looks it up.
fn install_tls() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        // rustls marks ring as old for lacking post-quantum key exchange.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        // An error means that another part of the program was first.
        let _ = provider.install_default();
    });
}

/// The proxy address when it can be used.
pub(super) fn check_proxy(proxy: &str) -> Result<String> {
    let proxy = trim(proxy);
    let reason = TransportReason::Proxy;
    let url = Url::parse(proxy)
        .map_err(|_| invalid("Invalid proxy URL. Expected http://host:port.", reason))?;
    match url.scheme() {
        "http" | "https" => Ok(proxy.to_owned()),
        scheme => Err(invalid(
            format!(
                "Unsupported proxy scheme \"{scheme}\". Only http:// and https:// proxies are supported."
            ),
            reason,
        )),
    }
}

/// The innermost cause, which says what happened. The outer layers only name each other.
pub(super) fn describe(error: reqwest::Error) -> String {
    // The address can hold a key in its query.
    let error = error.without_url();
    let mut cause: &dyn StdError = &error;
    while let Some(inner) = cause.source() {
        cause = inner;
    }
    cause.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_settings_share_a_client_and_its_connections() {
        let count = || CLIENTS.lock().unwrap_or_else(PoisonError::into_inner).len();
        let settings = ClientSettings {
            proxy: Some("http://127.0.0.1:3128".to_owned()),
            redirect: Redirect::Refuse,
        };
        http_client(&settings).expect("a client");
        let before = count();
        http_client(&settings).expect("the same client");
        assert_eq!(count(), before);
    }
}
