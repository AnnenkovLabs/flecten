//! Small pieces shared by the request handlers and by everything that calls out.

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use fl_base::{Error, Result};
use fl_daemon_core::{ProblemCode, body, refuse};
use fl_proto::Validate;
use reqwest::Client;
use serde_json::Value;

/// A std lock that survives a panic of another holder.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// TLS of the whole process uses ring; a second installation is ignored.
pub(crate) fn install_tls() {
    // The workspace builds TLS with ring only, which rustls marks as old.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Follows no redirect.
static STRICT: LazyLock<Option<Client>> = LazyLock::new(|| {
    install_tls();
    let mut client = Client::builder().redirect(reqwest::redirect::Policy::custom(|attempt| {
        attempt.error("redirects are refused")
    }));
    // A server may be on the local network.
    if let Some(choose) = fl_config::system_proxy() {
        client = client.proxy(reqwest::Proxy::custom(move |url| choose(url.as_str())));
    }
    client.build().ok()
});

/// Follows redirects, for downloads.
static FOLLOWING: LazyLock<Option<Client>> = LazyLock::new(|| {
    install_tls();
    Client::builder().build().ok()
});

pub(crate) fn client() -> Result<Client> {
    STRICT
        .clone()
        .ok_or_else(|| Error::internal("no HTTP client"))
}

pub(crate) fn download_client() -> Result<Client> {
    FOLLOWING
        .clone()
        .ok_or_else(|| Error::internal("no HTTP client"))
}

pub(crate) fn invalid_remote() -> Error {
    refuse(422, ProblemCode::InvalidRemote, "invalid request body")
}

/// A JSON body of a known shape.
pub(crate) async fn parse_body<T>(
    request: Request,
    parse: fn(Value) -> std::result::Result<T, fl_proto::Issue>,
) -> Result<T> {
    parse(body(request).await?).map_err(|_| invalid_remote())
}

/// `parse_body` for a type of the protocol.
pub(crate) async fn parse_record<T: Validate + serde::de::DeserializeOwned>(
    request: Request,
) -> Result<T> {
    let mut value: T =
        fl_base::json::from_value(body(request).await?).map_err(|_| invalid_remote())?;
    value.validate("").map_err(|_| invalid_remote())?;
    Ok(value)
}

pub(crate) fn set_cookie(response: &mut Response, cookie: &str) {
    if let Ok(value) = HeaderValue::from_str(cookie) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
}
