//! Requests to other computers.

use std::sync::LazyLock;

use fl_base::{Abort, BoxFuture, Error, Result, abortable, codes};
use reqwest::{Client, RequestBuilder, Response};
use serde_json::Value;

/// The largest document another computer may answer with.
const MAX_ANSWER: usize = 64 * 1024 * 1024;

static CLIENT: LazyLock<Option<Client>> = LazyLock::new(|| {
    // Ignored when a provider is already installed.
    // The workspace builds TLS with ring only, which rustls marks as old.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut client = Client::builder().redirect(reqwest::redirect::Policy::custom(|attempt| {
        attempt.error("redirects are refused")
    }));
    // Another computer is often on the local network or behind a tunnel here.
    if let Some(choose) = fl_config::system_proxy() {
        client = client.proxy(reqwest::Proxy::custom(move |url| choose(url.as_str())));
    }
    client.build().ok()
});

pub(crate) fn client() -> Result<Client> {
    CLIENT
        .clone()
        .ok_or_else(|| Error::internal("no HTTP client"))
}

/// Why a request got no answer.
pub(crate) struct Failed {
    /// The certificate of the other side was not accepted.
    pub(crate) tls: bool,
}

fn certificate(error: &(dyn std::error::Error + 'static)) -> bool {
    if let Some(found) = error.downcast_ref::<rustls::Error>() {
        return matches!(
            found,
            rustls::Error::InvalidCertificate(_) | rustls::Error::InvalidCertRevocationList(_)
        );
    }
    let wrapped = error
        .downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::get_ref);
    wrapped.is_some_and(|inner| certificate(inner)) || error.source().is_some_and(certificate)
}

/// Sends a request until `signal` stops. The answer's body is read with `read`.
pub(crate) fn send(
    request: RequestBuilder,
    signal: &Abort,
) -> BoxFuture<'static, Result<Response, Failed>> {
    let signal = signal.clone();
    Box::pin(async move {
        tokio::select! {
            biased;
            _ = signal.cancelled() => Err(Failed { tls: false }),
            answer = request.send() => answer.map_err(|error| Failed { tls: certificate(&error) }),
        }
    })
}

/// The whole body of an answer, bounded.
pub(crate) fn bytes(mut response: Response, signal: &Abort) -> BoxFuture<'static, Result<Vec<u8>>> {
    let read = async move {
        let mut body = Vec::new();
        loop {
            let chunk = response.chunk().await.map_err(|error| {
                Error::new(codes::IO, "The answer was cut off.").with_source(error)
            })?;
            let Some(chunk) = chunk else { return Ok(body) };
            if body.len() + chunk.len() > MAX_ANSWER {
                return Err(Error::new(codes::TOO_LARGE, "The answer is too large."));
            }
            body.extend_from_slice(&chunk);
        }
    };
    abortable(Box::pin(read), signal)
}

/// The body of an answer as JSON.
pub(crate) fn json(response: Response, signal: &Abort) -> BoxFuture<'static, Result<Value>> {
    let body = bytes(response, signal);
    Box::pin(async move {
        fl_base::json::from_slice(&body.await?)
            .map_err(|_| Error::new(codes::INVALID_JSON, "The computer answered with no JSON."))
    })
}
