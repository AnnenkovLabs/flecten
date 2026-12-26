//! Calls, their failures, and polling of remote jobs.

use std::time::Duration;

use bytes::Bytes;
use fl_base::time::now_ms;
use fl_base::{Error, Result, utf16};
use fl_provider_wire::{parse_retry_after, retry_delay};
use futures_util::{StreamExt, stream::BoxStream};
use reqwest::Response;
use reqwest::header::{HeaderMap, RETRY_AFTER};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::context::{ImageContext, unreachable_host};
use crate::error::{ImageErrorKind, invalid};
use crate::request::Call;
use crate::types::ImageService;

const MAX_RESPONSE_BYTES: usize = 200 * 1024 * 1024;
const RATE_LIMIT_RETRIES: u32 = 2;
const POLL_INTERVAL: Duration = Duration::from_millis(1_200);
const POLL_FAILURES: u32 = 4;

/// Codes the services themselves use for a refused prompt or picture.
const MODERATION_CODES: [&str; 5] = [
    "moderation_blocked",
    "content_policy_violation",
    "contentFilter",
    "content_filter",
    "content_moderation",
];

/// The body of an answer; a lost connection is a transient failure.
pub(crate) fn body_of(response: Response) -> BoxStream<'static, Result<Bytes>> {
    let url = response.url().to_string();
    response
        .bytes_stream()
        .map(move |piece| piece.map_err(|error| unreachable_host(&url, error)))
        .boxed()
}

pub(crate) async fn read_bytes(
    context: &ImageContext,
    response: Response,
    limit: usize,
) -> Result<Vec<u8>> {
    let mut body = body_of(response);
    let mut bytes = Vec::new();
    loop {
        let piece = tokio::select! {
            biased;
            reason = context.signal.cancelled() => return Err(reason),
            piece = body.next() => piece,
        };
        let Some(piece) = piece else { return Ok(bytes) };
        let piece = piece?;
        if bytes.len() + piece.len() > limit {
            let mib = limit / 1024 / 1024;
            return Err(invalid(format!("the answer is larger than {mib} MiB")));
        }
        bytes.extend_from_slice(&piece);
    }
}

pub(crate) fn kind_of_status(status: u16) -> ImageErrorKind {
    match status {
        401 => ImageErrorKind::Auth,
        402 | 429 => ImageErrorKind::Quota,
        408 | 500.. => ImageErrorKind::Transient,
        _ => ImageErrorKind::Invalid,
    }
}

/// The code and message in the error shapes the supported services answer with.
pub(crate) fn service_error(body: &Value) -> (Option<&str>, Option<&str>) {
    if !body.is_object() {
        return (None, None);
    }
    let source = body
        .get("error")
        .filter(|error| error.is_object())
        .unwrap_or(body);
    fn string(value: Option<&Value>) -> Option<&str> {
        value
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    }
    let first = source.get("detail").and_then(|detail| detail.get(0));
    let first = |key: &str| string(first.and_then(|first| first.get(key)));
    let code = string(source.get("code"))
        .or_else(|| string(source.get("name")))
        .or_else(|| first("type"))
        .or_else(|| string(source.get("error_type")));
    let message = string(source.get("message"))
        .or_else(|| first("msg"))
        .or_else(|| string(source.get("detail")))
        .or_else(|| string(source.get("error")))
        .or_else(|| string(source.get("errors").and_then(|errors| errors.get(0))));
    (code, message)
}

/// The failure a service described in `body`.
pub(crate) fn failure_of(service: &ImageService, body: &Value, status: Option<u16>) -> Error {
    let (code, message) = service_error(body);
    let kind = if code.is_some_and(|code| MODERATION_CODES.contains(&code)) {
        ImageErrorKind::Moderation
    } else {
        status.map_or(ImageErrorKind::Invalid, kind_of_status)
    };
    let detail = utf16::head(message.or(code).unwrap_or("no explanation"), 600);
    let answered = status
        .map(|status| format!(" answered {status}"))
        .unwrap_or_default();
    let error = kind.error(format!("{}{answered}: {detail}", service.name));
    match status {
        Some(status) => error.with_status(status),
        None => error,
    }
}

/// One authorized call. A rate limit is waited out because nothing was produced yet; any other
/// failure is returned to the agent, since repeating a paid request could charge twice.
pub(crate) async fn send(
    context: &ImageContext,
    service: &ImageService,
    call: &Call,
) -> Result<Response> {
    let mut attempt = 0;
    loop {
        let response = context.fetch(call).await?;
        let status = response.status().as_u16();
        if response.status().is_success() {
            return Ok(response);
        }
        if response.status().is_redirection() {
            return Err(
                service.refuses("redirected the request; set its final address in Settings")
            );
        }
        let wait = retry_after(response.headers());
        let text = read_bytes(context, response, 1024 * 1024).await?;
        if status == 429 && attempt < RATE_LIMIT_RETRIES {
            context.signal.sleep(retry_delay(attempt, wait)).await?;
            attempt += 1;
            continue;
        }
        let body = fl_base::json::from_slice(&text)
            .unwrap_or_else(|_| json!({ "message": String::from_utf8_lossy(&text).trim() }));
        return Err(failure_of(service, &body, Some(status)));
    }
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?;
    parse_retry_after(value, now_ms())
}

pub(crate) async fn read_json(
    context: &ImageContext,
    service: &ImageService,
    response: Response,
) -> Result<Value> {
    let bytes = read_bytes(context, response, MAX_RESPONSE_BYTES).await?;
    fl_base::json::from_slice(&bytes).map_err(|_| {
        invalid(format!(
            "{} answered with something other than JSON",
            service.name
        ))
    })
}

/// `send` and `read_json`.
pub(crate) async fn call_json(
    context: &ImageContext,
    service: &ImageService,
    call: &Call,
) -> Result<Value> {
    let response = send(context, service, call).await?;
    read_json(context, service, response).await
}

/// The shape a service promised, or the failure that says it did not keep it.
pub(crate) fn expect<T: DeserializeOwned>(service: &ImageService, value: Value) -> Result<T> {
    fl_base::json::from_value(value).map_err(|_| service.unexpected())
}

/// Asks until `read` returns a value. A few failed polls in a row do not lose a paid picture.
pub(crate) async fn poll<T>(
    context: &ImageContext,
    service: &ImageService,
    call: &Call,
    mut read: impl FnMut(Value) -> Result<Option<T>>,
) -> Result<T> {
    let mut failures = 0;
    loop {
        match call_json(context, service, call).await {
            Ok(body) => {
                failures = 0;
                if let Some(done) = read(body)? {
                    return Ok(done);
                }
            }
            Err(error) => {
                // A busy status address says nothing about the job.
                let passing = ImageErrorKind::of(&error) == Some(ImageErrorKind::Transient)
                    || error.status() == Some(429);
                failures += 1;
                if !passing || failures >= POLL_FAILURES {
                    return Err(error);
                }
            }
        }
        context.signal.sleep(POLL_INTERVAL).await?;
    }
}
