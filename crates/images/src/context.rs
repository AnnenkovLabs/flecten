//! The only way out to the network for a generation: policy, proxy and cancellation.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_ports::SandboxPolicy;
use fl_provider_wire::{ClientSettings, Redirect, http_client};
use reqwest::Url;

use crate::error::{ImageErrorKind, invalid};
use crate::request::Call;
use crate::types::ImageStep;

const CANCEL_TIMEOUT: Duration = Duration::from_millis(5_000);

/// Why an address may not be reached, or nothing when it may.
pub type NetworkProblem = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;
/// Gets every step of every picture.
pub type Report = Arc<dyn Fn(ImageStep) + Send + Sync>;

/// Why the network policy keeps an address out of reach, or nothing when it does not.
pub fn network_problem(url: &str, sandbox: Option<&dyn SandboxPolicy>) -> Option<String> {
    let Ok(url) = Url::parse(url) else {
        return Some("the address is not a valid URL".to_owned());
    };
    if !matches!(url.scheme(), "https" | "http") {
        return Some(format!("unsupported address {}:", url.scheme()));
    }
    let host = url.host_str().unwrap_or_default();
    let decision = sandbox?.check_network(host);
    (!decision.allowed)
        .then(|| format!("network access denied for \"{host}\": {}", decision.reason))
}

/// What a context is made of.
#[derive(Clone)]
pub struct ContextOptions {
    pub signal: Abort,
    pub proxy: Option<String>,
    pub network_problem: NetworkProblem,
    pub report: Report,
}

/// What a running request may do.
#[derive(Clone)]
pub struct ImageContext {
    pub(crate) signal: Abort,
    pub(crate) proxy: Option<String>,
    pub(crate) network_problem: NetworkProblem,
    pub(crate) report: Report,
    /// Told when a finished picture came in.
    pub(crate) arrived: Arc<dyn Fn() + Send + Sync>,
}

impl ImageContext {
    pub fn new(options: ContextOptions) -> Self {
        Self {
            signal: options.signal,
            proxy: options.proxy,
            network_problem: options.network_problem,
            report: options.report,
            arrived: Arc::new(|| {}),
        }
    }

    pub(crate) fn report(&self, step: ImageStep) {
        (self.report)(step);
    }

    pub(crate) fn arrived(&self) {
        (self.arrived)();
    }

    fn request(&self, call: &Call) -> Result<reqwest::RequestBuilder> {
        let client = http_client(&ClientSettings {
            proxy: self.proxy.clone(),
            redirect: Redirect::Manual,
        })?;
        call.on(&client)
    }

    /// Sends a call and waits for the headers. Redirects are answers.
    pub(crate) async fn fetch(&self, call: &Call) -> Result<reqwest::Response> {
        if let Some(problem) = (self.network_problem)(&call.url) {
            return Err(invalid(problem));
        }
        let request = self.request(call)?;
        let answer = tokio::select! {
            biased;
            reason = self.signal.cancelled() => return Err(reason),
            answer = request.send() => answer,
        };
        answer.map_err(|error| {
            self.signal
                .check()
                .err()
                .unwrap_or_else(|| unreachable_host(&call.url, error))
        })
    }

    /// Tells a service to stop a job, also after the signal stopped. Best effort.
    pub(crate) fn cancel(&self, call: Call) -> BoxFuture<'static, ()> {
        let context = self.clone();
        Box::pin(async move {
            if (context.network_problem)(&call.url).is_some() {
                return;
            }
            if let Ok(request) = context.request(&call) {
                // Nothing can be done about a failure here.
                let _ = request.timeout(CANCEL_TIMEOUT).send().await;
            }
        })
    }
}

pub(crate) fn unreachable_host(url: &str, error: reqwest::Error) -> fl_base::Error {
    let host = Url::parse(url).ok().and_then(|url| {
        let host = url.host_str()?;
        Some(match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        })
    });
    let error = error.without_url();
    let mut cause: &dyn std::error::Error = &error;
    while let Some(inner) = cause.source() {
        cause = inner;
    }
    let host = host.unwrap_or_default();
    ImageErrorKind::Transient.error(format!("could not reach {host}: {cause}"))
}
