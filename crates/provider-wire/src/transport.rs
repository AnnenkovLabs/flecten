//! HTTP to a provider: one request with a deadline for its headers, and a body that stops when it
//! goes silent. Retries are the matter of `post_stream`.

mod client;
mod headers;
mod message;

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use fl_base::error::{Error, codes};
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Result};
use futures_util::{StreamExt, stream};
use reqwest::header::HeaderMap;

use crate::error::{Origin, ProviderError, TransportReason};
use crate::limit_windows::header;
use crate::number::parse_retry_after;

pub use client::{ClientSettings, Redirect, USER_AGENT, http_client};
pub use headers::{is_secret_header, merge_headers, sanitize_body};
pub(crate) use message::error_text;
pub use message::{ByteStream, HttpRequest, HttpResponse};

const DEFAULT_TIMEOUT: Duration = Duration::from_millis(120_000);

/// Statuses that a second try can change.
pub(crate) fn is_retryable_status(status: u16) -> bool {
    matches!(status, 408 | 409 | 425 | 429 | 500 | 502 | 503 | 504 | 529)
}

/// What a refusal with an HTTP status becomes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HttpErrors {
    /// An error with status, `retry-after` and the start of the body. Redirects are answers.
    #[default]
    Fail,
    /// An answer like any other: adapters classify it with its headers.
    Answer,
}

#[derive(Clone, Default)]
pub struct ProviderFetchOptions {
    /// `http://` or `https://`. `NO_PROXY` still applies.
    pub proxy: Option<String>,
    /// Until the headers arrive; 120 seconds unless set.
    pub timeout: Option<Duration>,
    /// The longest silence between two pieces of a body; no limit unless set.
    pub idle_timeout: Option<Duration>,
    /// For every request; a header of the request replaces the one of the same name.
    pub headers: HeaderMap,
    pub http_errors: HttpErrors,
}

/// Sends requests to one provider. A wrapper can look at the answers on their way.
pub trait ProviderFetch: Send + Sync {
    /// Resolves with the headers; the body follows. When `signal` stops, the request ends with its
    /// reason, and so does the body.
    fn send(
        &self,
        request: HttpRequest,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<HttpResponse>>;
}

/// The way to a provider with these settings. Equal settings share connections.
pub fn create_provider_fetch(options: ProviderFetchOptions) -> Result<Arc<dyn ProviderFetch>> {
    let mut options = options;
    options.proxy = options
        .proxy
        .as_deref()
        .map(client::check_proxy)
        .transpose()?;
    options.timeout = options.timeout.filter(|time| !time.is_zero());
    options.idle_timeout = options.idle_timeout.filter(|time| !time.is_zero());
    Ok(Arc::new(Transport(Arc::new(options))))
}

struct Transport(Arc<ProviderFetchOptions>);

impl ProviderFetch for Transport {
    fn send(
        &self,
        request: HttpRequest,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<HttpResponse>> {
        let options = Arc::clone(&self.0);
        let signal = signal.clone();
        Box::pin(async move { options.send(request, signal).await })
    }
}

fn transport_error(reason: TransportReason) -> ProviderError {
    ProviderError::new(Origin::Transport(reason))
}

impl ProviderFetchOptions {
    async fn send(&self, request: HttpRequest, signal: Abort) -> Result<HttpResponse> {
        signal.check()?;
        let timeout = self.timeout.unwrap_or(DEFAULT_TIMEOUT);
        let client = http_client(&ClientSettings {
            proxy: self.proxy.clone(),
            redirect: request.redirect,
        })?;
        let mut headers = self.headers.clone();
        // `extend` appends a second value, `insert` replaces.
        for (name, value) in &request.headers {
            headers.insert(name.clone(), value.clone());
        }
        let mut call = client
            .request(request.method, &request.url)
            .headers(headers.clone());
        if let Some(body) = request.body {
            call = call.body(body);
        }
        let answer = tokio::select! {
            biased;
            reason = signal.cancelled() => return Err(reason),
            answer = tokio::time::timeout(timeout, call.send()) => answer,
        };
        let answer = match answer {
            Ok(answer) => answer.map_err(|error| self.failure(error, &headers))?,
            Err(_) => {
                let detail = transport_error(TransportReason::Timeout);
                let message = format!("Provider timed out after {} ms.", timeout.as_millis());
                return Err(ProviderError {
                    retryable: true,
                    ..detail
                }
                .error(message));
            }
        };
        let status = answer.status();
        let response = HttpResponse {
            status: status.as_u16(),
            headers: answer.headers().clone(),
            body: watched(answer, signal, self.idle_timeout, headers.clone()),
        };
        let is_answer = status.is_success() || matches!(status.as_u16(), 301..=303 | 307 | 308);
        if is_answer || self.http_errors == HttpErrors::Answer {
            return Ok(response);
        }
        Err(refused(response, &headers).await)
    }

    /// A request that got no answer.
    fn failure(&self, error: reqwest::Error, headers: &HeaderMap) -> Error {
        let is_unreachable = error.is_connect();
        let can_retry = !error.is_builder() && !error.is_redirect();
        let cause = sanitize_body(&client::describe(error), headers);
        if self.proxy.is_some() && is_unreachable {
            let message = format!("Proxy connection failed: {cause}");
            return transport_error(TransportReason::Proxy).error(message);
        }
        let detail = transport_error(TransportReason::Network);
        let message = format!("Could not reach provider: {cause}");
        ProviderError {
            retryable: can_retry,
            ..detail
        }
        .error(message)
    }
}

/// The error for a status that is not an answer.
async fn refused(response: HttpResponse, headers: &HeaderMap) -> Error {
    let status = response.status;
    let retry_after = header(&response.headers, "retry-after")
        .and_then(|value| parse_retry_after(value, now_ms()));
    let body = error_text(response.body).await;
    ProviderError {
        status: Some(status),
        retryable: is_retryable_status(status),
        retry_after,
        body: sanitize_body(&body, headers),
        ..transport_error(TransportReason::Http)
    }
    .error(format!("Provider returned HTTP {status}."))
}

/// The body of an answer. It ends with an error when `signal` stops or nothing arrives for `idle`.
fn watched(
    answer: reqwest::Response,
    signal: Abort,
    idle: Option<Duration>,
    headers: HeaderMap,
) -> ByteStream {
    let source = answer.bytes_stream().boxed();
    let state = (source, signal.cancelled(), headers);
    stream::unfold(Some(state), move |state| async move {
        let (mut source, mut stopped, headers) = state?;
        let piece = async {
            match idle {
                Some(idle) => tokio::time::timeout(idle, source.next())
                    .await
                    .map_err(|_| idle),
                None => Ok(source.next().await),
            }
        };
        let piece = tokio::select! {
            biased;
            reason = &mut stopped => return Some((Err(reason), None)),
            piece = piece => piece,
        };
        let failed = |reason, message: String| {
            Err(ProviderError {
                retryable: true,
                ..transport_error(reason)
            }
            .error(message))
        };
        let result: Result<Bytes> = match piece {
            Ok(None) => return None,
            Ok(Some(Ok(bytes))) => return Some((Ok(bytes), Some((source, stopped, headers)))),
            Ok(Some(Err(error))) => {
                let cause = sanitize_body(&client::describe(error), &headers);
                failed(
                    TransportReason::Network,
                    format!("The provider broke off its answer: {cause}"),
                )
            }
            Err(idle) => failed(
                TransportReason::Timeout,
                format!("Provider stream stalled for {} ms.", idle.as_millis()),
            ),
        };
        Some((result, None))
    })
    .boxed()
}

/// An address or a header that cannot be sent.
fn invalid(message: impl Into<String>, reason: TransportReason) -> Error {
    let mut error = transport_error(reason).error(message);
    error.code = codes::INVALID_INPUT;
    error
}
