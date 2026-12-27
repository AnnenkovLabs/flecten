//! A hook that is an HTTP endpoint: the request is posted, the answer read back.

use std::sync::LazyLock;

use fl_base::Abort;
use fl_events::hooks::HookName;
use fl_proto::hooks::HookConfiguration;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};

use crate::capture::{Captured, Collected, timeout};

static CLIENT: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| {
    // rustls marks ring as old for lacking post-quantum key exchange. An error means that another
    // part of the program installed a provider first.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    // A redirect could carry the headers of the hook to another address.
    let mut client =
        reqwest::Client::builder().redirect(reqwest::redirect::Policy::custom(|attempt| {
            attempt.error("unexpected redirect")
        }));
    // A hook may listen on this computer.
    if let Some(choose) = fl_config::system_proxy() {
        client = client.proxy(reqwest::Proxy::custom(move |url| choose(url.as_str())));
    }
    client.build().map_err(describe)
});

fn describe(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut cause: &dyn std::error::Error = &error;
    while let Some(inner) = cause.source() {
        cause = inner;
    }
    cause.to_string()
}

fn headers(hook: &HookConfiguration, event: HookName) -> Result<HeaderMap, String> {
    let fixed = [
        ("content-type", "application/json"),
        ("x-flecten-hook-event", event.as_str()),
        ("x-liquid-hook-event", event.as_str()),
    ];
    let mut headers = HeaderMap::new();
    let own = hook
        .headers
        .iter()
        .flatten()
        .map(|(k, v)| (k.as_str(), v.as_str()));
    for (name, value) in own.chain(fixed) {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| format!("invalid header name: {name}"))?;
        let value =
            HeaderValue::from_str(value).map_err(|_| format!("invalid value of header {name}"))?;
        headers.insert(name, value);
    }
    Ok(headers)
}

async fn post(url: reqwest::Url, headers: HeaderMap, body: String) -> Result<Captured, String> {
    let client = CLIENT.as_ref().map_err(Clone::clone)?;
    let mut response = client
        .post(url)
        .headers(headers)
        .body(body)
        .send()
        .await
        .map_err(describe)?;
    if !response.status().is_success() {
        return Err(format!("hook HTTP {}", response.status().as_u16()));
    }
    let mut stdout = Collected::default();
    while let Some(chunk) = response.chunk().await.map_err(describe)? {
        if !stdout.push(&chunk) {
            break;
        }
    }
    let mut captured = Captured::answered(stdout.text());
    if stdout.truncated {
        captured.mark_overflow();
    }
    Ok(captured)
}

pub(crate) async fn run(
    hook: &HookConfiguration,
    event: HookName,
    body: String,
    signal: &Abort,
) -> Captured {
    let Some(address) = hook.url.as_deref().filter(|url| !url.is_empty()) else {
        return Captured::failed("hook URL is empty");
    };
    let Ok(url) = reqwest::Url::parse(address) else {
        return Captured::failed("hook URL is invalid");
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Captured::failed("hook URL must use http or https");
    }
    if signal.check().is_err() {
        return Captured::aborted();
    }
    let headers = match headers(hook, event) {
        Ok(headers) => headers,
        Err(error) => return Captured::failed(error),
    };
    tokio::select! {
        answer = tokio::time::timeout(timeout(hook), post(url, headers, body)) => match answer {
            Ok(Ok(captured)) => captured,
            Ok(Err(error)) => Captured::failed(error),
            Err(_) => Captured::timed_out(),
        },
        _ = signal.cancelled() => Captured::aborted(),
    }
}
