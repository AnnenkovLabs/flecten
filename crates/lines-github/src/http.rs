//! One request to GitHub: a 20 s deadline, conditional when an ETag is given, rate limits respected.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use fl_base::error::Code;
use fl_base::{Abort, Error, Result, abortable, redact, time, utf16};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::Value;

const TIMEOUT: Duration = Duration::from_secs(20);
/// GitHub refused the request; `Accepted` may name the permissions it takes.
pub(crate) const REFUSED: Code = Code::new("github_refused");
/// GitHub asked us to wait; `Until` says until when.
pub(crate) const RATE_LIMITED: Code = Code::new("github_rate_limited");
/// GitHub could not be reached.
pub(crate) const UNREACHABLE: Code = Code::new("github_unreachable");

/// The permissions the endpoint takes, as GitHub names them on a refusal.
pub(crate) struct Accepted(pub String);
/// Epoch milliseconds.
pub(crate) struct Until(pub i64);

/// Whether the same request may work later.
pub(crate) fn transient(error: &Error) -> bool {
    error.code == RATE_LIMITED
        || error.code == UNREACHABLE
        || error.code == fl_base::codes::TIMEOUT
        || error.code == fl_base::codes::CANCELLED
        || error.status().is_some_and(|status| status >= 500)
}

#[derive(Default)]
pub(crate) struct Call<'a> {
    pub body: Option<Value>,
    pub etag: Option<String>,
    pub accept: Option<&'a str>,
    pub signal: Option<&'a Abort>,
}

pub(crate) struct Reply {
    pub status: u16,
    pub text: String,
    pub etag: Option<String>,
}

impl Reply {
    /// Nothing for an answer without a body.
    pub fn json<T: DeserializeOwned>(&self) -> Result<Option<T>> {
        if self.status == 304 || self.status == 204 {
            return Ok(None);
        }
        let parsed = fl_base::json::from_str(&self.text);
        parsed
            .map(Some)
            .map_err(|error| Error::invalid(format!("Unexpected answer of GitHub: {error}")))
    }
}

/// A `.` or `..` segment would be folded away and reach another resource.
fn walks(path: &str) -> bool {
    let route = path.split('?').next().unwrap_or_default();
    let odd = |c: char| c.is_control() || c == '#';
    path.chars().any(odd)
        || route.split(['/', '\\']).any(|segment| {
            let segment = segment.to_ascii_lowercase().replace("%2e", ".");
            segment == "." || segment == ".."
        })
}

pub(crate) struct Api {
    pub base: String,
    client: reqwest::Client,
    /// No request goes out before this time.
    paused_until: AtomicI64,
}

fn limited(until: i64) -> Error {
    let text = "GitHub is limiting requests. Try again in a few minutes.";
    Error::new(RATE_LIMITED, text)
        .with_status(429)
        .with_detail(Until(until))
}

impl Api {
    pub fn new(base: String) -> Result<Self> {
        // Fails only when another part of the process installed a provider first.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .build()
            .map_err(|error| Error::internal(error.to_string()))?;
        Ok(Self {
            base,
            client,
            paused_until: AtomicI64::new(0),
        })
    }

    pub fn paused(&self) -> bool {
        time::now_ms() < self.paused_until.load(Ordering::SeqCst)
    }

    pub fn pause_until(&self, until: i64) {
        self.paused_until.store(until, Ordering::SeqCst);
    }

    pub async fn send(
        &self,
        method: &str,
        path: &str,
        token: &str,
        call: Call<'_>,
    ) -> Result<Reply> {
        if self.paused() {
            return Err(limited(self.paused_until.load(Ordering::SeqCst)));
        }
        if walks(path) {
            return Err(Error::invalid(
                "A path on GitHub cannot contain . or .. parts.",
            ));
        }
        let deadline = match call.signal {
            Some(signal) => signal.with_timeout(TIMEOUT),
            None => Abort::timeout(TIMEOUT),
        };
        let work = self.exchange(method, path, token, call);
        abortable(Box::pin(work), &deadline).await
    }

    async fn exchange(
        &self,
        method: &str,
        path: &str,
        token: &str,
        call: Call<'_>,
    ) -> Result<Reply> {
        let unreachable = |error: reqwest::Error| {
            Error::new(
                UNREACHABLE,
                format!("GitHub could not be reached: {}", error.without_url()),
            )
        };
        let verb = Method::from_bytes(method.as_bytes())
            .map_err(|error| Error::internal(error.to_string()))?;
        let mut request = self
            .client
            .request(verb, format!("{}{path}", self.base))
            .header(
                "Accept",
                call.accept.unwrap_or("application/vnd.github+json"),
            )
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "Flecten");
        if !token.is_empty() {
            request = request.bearer_auth(token);
        }
        if let Some(etag) = &call.etag {
            request = request.header("If-None-Match", etag);
        }
        if let Some(body) = &call.body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(unreachable)?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            let value = response.headers().get(name)?.to_str().ok()?;
            Some(value.to_owned())
        };
        let number = |name: &str| {
            header(name)
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or(0)
        };
        let spent = header("x-ratelimit-remaining").as_deref() == Some("0");
        let reset = number("x-ratelimit-reset").saturating_mul(1000);
        let wait = number("retry-after").saturating_mul(1000);
        if status == 403 || status == 429 {
            if wait > 0 || spent || status == 429 {
                let asked = if wait > 0 { time::now_ms() + wait } else { 0 };
                let until = asked.max(if spent { reset } else { 0 });
                self.pause_until(until);
                return Err(limited(if until > 0 {
                    until
                } else {
                    time::now_ms() + 60_000
                }));
            }
        } else if spent && reset > time::now_ms() {
            self.pause_until(reset);
        }
        let etag = header("etag");
        let accepted = header("x-accepted-github-permissions");
        if status != 304 && !response.status().is_success() {
            let body = response.bytes().await.unwrap_or_default();
            let said: Option<Value> = serde_json::from_slice(&body).ok();
            let said = said
                .as_ref()
                .and_then(|value| value["message"].as_str())
                .map(|message| format!(" {}", utf16::head(message, 300)))
                .unwrap_or_default();
            let route = path.split('?').next().unwrap_or_default();
            let text = format!("GitHub answered {status} to {method} {route}.{said}");
            let error = Error::new(REFUSED, redact::redact(&text)).with_status(status);
            return Err(match accepted {
                Some(accepted) => error.with_detail(Accepted(accepted)),
                None => error,
            });
        }
        let text = match status {
            204 | 304 => String::new(),
            _ => response.text().await.map_err(unreachable)?,
        };
        Ok(Reply { status, text, etag })
    }
}
