//! A request to a model with its retries and what its answer says about limits.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use fl_base::error::Retry;
use fl_base::hash::random_bytes;
use fl_base::json;
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::OnRateLimit;
use futures_util::{StreamExt, stream};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::Value;

use crate::error::{
    CONTEXT_LENGTH_EXCEEDED, FailureKind, MAX_RETRY_AFTER, Origin, ProviderError, TransportReason,
    is_context_code,
};
use crate::failover::is_quota_code;
use crate::limit_windows::header;
use crate::number::{millis, parse_retry_after};
use crate::rate_limit::{
    QuotaScope, RateLimitState, active_rate_limit, parse_rate_limit, provider_error_code,
    record_rate_limit,
};
use crate::stream_error::{classify, is_context_overflow};
use crate::transport::{
    HttpRequest, HttpResponse, ProviderFetch, Redirect, error_text, is_retryable_status,
    sanitize_body,
};

const RETRY_BASE: Duration = Duration::from_millis(500);
const RETRY_MAX: Duration = Duration::from_millis(8000);

/// A request that streams its answer.
pub struct PostOptions {
    pub url: String,
    /// `content-type` and `accept` are added unless they are here.
    pub headers: HeaderMap,
    pub body: Value,
    /// How often a failed request is sent again.
    pub retries: u32,
    /// Told before a wait for a rate limit.
    pub on_rate_limit: Option<OnRateLimit>,
    /// Whose limits stop the request, and get what its answer says.
    pub scope: Option<QuotaScope>,
    pub fetch: Arc<dyn ProviderFetch>,
}

impl PostOptions {
    pub fn new(url: &str, body: Value, fetch: Arc<dyn ProviderFetch>) -> Self {
        Self {
            url: url.to_owned(),
            headers: HeaderMap::new(),
            body,
            retries: 2,
            on_rate_limit: None,
            scope: None,
            fetch,
        }
    }
}

/// How long to wait before attempt `attempt` + 2: what the provider asked for, at most 30 seconds,
/// or a doubling delay with jitter.
pub fn retry_delay(attempt: u32, retry_after: Option<Duration>) -> Duration {
    let random = f64::from(u32::from_le_bytes(random_bytes())) / f64::from(u32::MAX);
    jittered(attempt, retry_after, random)
}

fn jittered(attempt: u32, retry_after: Option<Duration>, random: f64) -> Duration {
    if let Some(wait) = retry_after {
        return wait.min(MAX_RETRY_AFTER);
    }
    let ceiling = RETRY_BASE
        .saturating_mul(2_u32.saturating_pow(attempt))
        .min(RETRY_MAX);
    Duration::from_millis((ceiling.as_millis() as f64 * (0.5 + random * 0.5)).round() as u64)
}

/// Sends a request until it is answered or cannot succeed. A limit that lasts longer than 30
/// seconds is an error at once, also when an earlier request met it.
pub fn post_stream(
    options: PostOptions,
    signal: &Abort,
) -> BoxFuture<'static, Result<HttpResponse>> {
    let signal = signal.clone();
    Box::pin(async move { send(options, signal).await })
}

async fn send(options: PostOptions, signal: Abort) -> Result<HttpResponse> {
    signal.check()?;
    let now = now_ms();
    if let Some(limit) = options
        .scope
        .as_ref()
        .and_then(|scope| active_rate_limit(scope, now))
    {
        return Err(still_limited(limit, now));
    }
    let mut request = HttpRequest::post(&options.url, Bytes::from(json::stringify(&options.body)));
    request.redirect = Redirect::SameHost;
    request
        .headers
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    request
        .headers
        .insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
    for (name, value) in &options.headers {
        request.headers.insert(name.clone(), value.clone());
    }
    let mut attempt = 0;
    loop {
        let answer = match options.fetch.send(request.clone(), &signal).await {
            Ok(response) if response.is_ok() => options.accept(response).await,
            Ok(response) => Err(options.refused(response).await),
            Err(error) => Err(error),
        };
        let error = match answer {
            Ok(response) => return Ok(response),
            Err(error) => error,
        };
        signal.check()?;
        let waits_long = ProviderError::of(&error).is_some_and(ProviderError::waits_long);
        let Retry { allowed, after } = error.retry();
        if !allowed || waits_long || attempt >= options.retries {
            return Err(error);
        }
        let delay = retry_delay(attempt, after);
        attempt += 1;
        if let (Some(429), Some(tell)) = (error.status(), &options.on_rate_limit) {
            tell(attempt, delay);
        }
        signal.sleep(delay).await?;
    }
}

fn http_error(status: u16) -> ProviderError {
    ProviderError {
        status: Some(status),
        ..ProviderError::new(Origin::Transport(TransportReason::Http))
    }
}

/// The error for a request that is not sent because the limit it would meet is known.
fn still_limited(limit: RateLimitState, now: i64) -> Error {
    let wait = limit.reset_at.map(|at| millis(at - now));
    let message = match wait {
        Some(wait) => format!("provider rate limit active for {} ms", wait.as_millis()),
        None => "provider quota exhausted without a reset time".to_owned(),
    };
    ProviderError {
        requested: false,
        retry_after: wait,
        limit_kind: limit.kind,
        reset_at: limit.reset_at,
        // The limit is why nothing is sent, also when the prompt that met it was too long.
        provider_code: limit.provider_code.filter(|code| !is_context_code(code)),
        ..http_error(limit.status.filter(|status| *status >= 400).unwrap_or(429))
    }
    .error(message)
}

impl PostOptions {
    fn record(&self, limit: Option<&RateLimitState>) {
        if let (Some(scope), Some(limit)) = (&self.scope, limit) {
            record_rate_limit(scope, limit);
        }
    }

    /// A stream, or JSON from a provider that does not stream and may have put an error into it.
    async fn accept(&self, response: HttpResponse) -> Result<HttpResponse> {
        let now = now_ms();
        let (status, headers) = (response.status, response.headers.clone());
        self.record(parse_rate_limit(Some(status), Some(&headers), None, now).as_ref());
        let content_type = response
            .header("content-type")
            .unwrap_or_default()
            .to_lowercase();
        if !content_type.contains("application/json") || content_type.contains("text/event-stream")
        {
            return Ok(response);
        }
        let text = response.text().await?;
        let body = json::parse(&text).unwrap_or_default();
        if body.get("error").is_none_or(Value::is_null) {
            let body = stream::iter([Ok(Bytes::from(text))]).boxed();
            return Ok(HttpResponse {
                status,
                headers,
                body,
            });
        }
        let failure = classify(&body, "provider returned a stream error");
        let is_overflow = is_context_overflow(Some(status), &body);
        let limit = parse_rate_limit(Some(status), Some(&headers), Some(&body), now);
        self.record(limit.as_ref().filter(|limit| limit.limited));
        let is_quota = failure.provider_code.as_deref().is_some_and(is_quota_code);
        let status = match failure.kind {
            _ if is_overflow => 400,
            FailureKind::RateLimit => 429,
            FailureKind::Unknown => 400,
            _ => 502,
        };
        let detail = http_error(status)
            .with_limit(limit)
            .with_code(&body, is_overflow);
        Err(ProviderError {
            retryable: !is_overflow && !is_quota && failure.kind.is_retryable(),
            body: sanitize_body(&text, &self.headers),
            ..detail
        }
        .error(format!(
            "provider error: {}",
            sanitize_body(&failure.message, &self.headers)
        )))
    }

    /// The error for a refusal: its whole body is read for facts, its start is shown.
    async fn refused(&self, response: HttpResponse) -> Error {
        let (status, headers) = (response.status, response.headers);
        let text = error_text(response.body).await;
        let now = now_ms();
        let body = json::parse(&text).unwrap_or_default();
        let is_overflow = is_context_overflow(Some(status), &body);
        let limit = parse_rate_limit(Some(status), Some(&headers), Some(&body), now);
        self.record(limit.as_ref());
        let asked = header(&headers, "retry-after").and_then(|value| parse_retry_after(value, now));
        let detail = ProviderError {
            retry_after: asked,
            ..http_error(status)
        }
        .with_limit(limit)
        .with_code(&body, is_overflow);
        let shown = sanitize_body(&text, &self.headers);
        let separator = if shown.is_empty() { "" } else { ": " };
        let message = format!("provider returned {status}{separator}{shown}");
        ProviderError {
            retryable: !is_overflow && is_retryable_status(status),
            body: shown,
            ..detail
        }
        .error(message)
    }
}

impl ProviderError {
    fn with_limit(self, limit: Option<RateLimitState>) -> Self {
        let Some(limit) = limit else { return self };
        Self {
            limit_kind: limit.kind,
            reset_at: limit.reset_at,
            // Many answers name the end of the current window; only a full one is waited for.
            retry_after: limit
                .retry_after
                .filter(|_| limit.limited)
                .or(self.retry_after),
            ..self
        }
    }

    fn with_code(self, body: &Value, is_overflow: bool) -> Self {
        let code = if is_overflow {
            Some(CONTEXT_LENGTH_EXCEEDED.to_owned())
        } else {
            provider_error_code(body)
        };
        Self {
            provider_code: code,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delay_doubles_with_jitter_and_never_passes_its_limits() {
        let ms = |attempt, random| jittered(attempt, None, random).as_millis();
        assert_eq!(
            [ms(0, 0.0), ms(0, 1.0), ms(1, 1.0), ms(3, 0.5)],
            [250, 500, 1000, 3000]
        );
        assert_eq!([ms(9, 1.0), ms(200, 1.0)], [8000, 8000]);
        let after = |seconds| jittered(5, Some(Duration::from_secs(seconds)), 1.0).as_secs();
        assert_eq!([after(0), after(12), after(90)], [0, 12, 30]);
    }
}
