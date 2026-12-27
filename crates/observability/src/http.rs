//! The one way telemetry talks to an endpoint.

use std::time::Duration;

use fl_base::{Error, Result};
use reqwest::StatusCode;
use serde_json::Value;

/// A client that never follows a redirect.
pub(crate) fn http_client() -> Result<reqwest::Client> {
    // Fails only when another part of the process installed a provider first. rustls calls ring
    // old for lacking post-quantum key exchange.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none());
    // A collector may run on this computer.
    if let Some(choose) = fl_config::system_proxy() {
        client = client.proxy(reqwest::Proxy::custom(move |url| choose(url.as_str())));
    }
    client
        .build()
        .map_err(|error| Error::internal(error.to_string()))
}

pub(crate) async fn post(
    client: &reqwest::Client,
    url: &str,
    body: &Value,
    timeout: Duration,
) -> Result<StatusCode> {
    let response = client.post(url).timeout(timeout).json(body).send().await;
    response
        .map(|response| response.status())
        .map_err(|error| Error::internal(error.without_url().to_string()))
}
