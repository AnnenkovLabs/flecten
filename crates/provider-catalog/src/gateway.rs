//! Public, unauthenticated probes that tell which relay software answers at an address.

use std::sync::Arc;
use std::time::Duration;

use fl_base::error::codes;
use fl_base::time::now_iso;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_proto::provider_protection::{
    GatewayConfidence, GatewayEvidence, GatewayKind, ProviderGatewayInspection,
};
use fl_provider_wire::{
    HeaderValue, HttpErrors, HttpRequest, HttpResponse, ProviderFetch, ProviderFetchOptions,
    Redirect, create_provider_fetch,
};
use futures_util::StreamExt;
use futures_util::future::join_all;
use url::Url;

use crate::gateway_signals::{
    classify_gateway, evidence, gateway_asset, gateway_branding, gateway_headers, gateway_status,
};

const MAXIMUM_BYTES: usize = 128 * 1024;
const DEADLINE: Duration = Duration::from_secs(4);
const UNAVAILABLE: &str = "The bounded public probe could not complete. No claim about the backend can be made from this failure.";
const NOT_SUCCESSFUL: &str =
    "The public probe did not return a successful response. Redirects are never followed.";

/// How to probe; the default sends real requests with a deadline of four seconds.
#[derive(Clone, Default)]
pub struct GatewayDetectionOptions {
    pub fetch: Option<Arc<dyn ProviderFetch>>,
    pub signal: Abort,
}

#[derive(Clone, Copy)]
enum Kind {
    Status,
    Page,
    Asset,
}

fn probes(base_url: &str) -> Option<Vec<(Url, Kind)>> {
    let base = Url::parse(base_url).ok()?;
    if !matches!(base.scheme(), "http" | "https")
        || !base.username().is_empty()
        || base.password().is_some()
    {
        return None;
    }
    let mut segments: Vec<&str> = base.path().split('/').filter(|s| !s.is_empty()).collect();
    if matches!(segments.last(), Some(&("v1" | "v1beta"))) {
        segments.pop();
    }
    let prefix: String = segments.iter().map(|s| format!("/{s}")).collect();
    let mut paths = vec![
        (format!("{prefix}/api/status"), Kind::Status),
        (format!("{prefix}/"), Kind::Page),
        (format!("{prefix}/favicon.ico"), Kind::Asset),
        (format!("{prefix}/logo.png"), Kind::Asset),
    ];
    if !prefix.is_empty() {
        paths.push(("/api/status".to_owned(), Kind::Status));
        paths.push(("/".to_owned(), Kind::Page));
    }
    let origin = Url::parse(&base.origin().ascii_serialization()).ok()?;
    Some(
        paths
            .into_iter()
            .map(|(path, kind)| {
                let mut url = origin.clone();
                url.set_path(&path);
                (url, kind)
            })
            .collect(),
    )
}

async fn read_bounded(response: HttpResponse, signal: &Abort) -> Result<Vec<u8>> {
    let mut body = response.body;
    let mut bytes = Vec::new();
    loop {
        let piece = tokio::select! {
            biased;
            reason = signal.cancelled() => return Err(reason),
            piece = body.next() => piece,
        };
        let Some(piece) = piece else {
            return Ok(bytes);
        };
        bytes.extend_from_slice(&piece?);
        if bytes.len() > MAXIMUM_BYTES {
            return Err(Error::new(
                codes::TOO_LARGE,
                "Gateway probe body limit exceeded.",
            ));
        }
    }
}

async fn probe(
    fetch: &dyn ProviderFetch,
    url: &Url,
    kind: Kind,
    signal: &Abort,
) -> Vec<GatewayEvidence> {
    let source = fl_base::utf16::head(url.as_str(), 2048);
    let mut request = HttpRequest::get(url.as_str());
    request.redirect = Redirect::Manual;
    let accept = match kind {
        Kind::Status => "application/json",
        Kind::Page => "text/html",
        Kind::Asset => "image/*",
    };
    request
        .headers
        .insert("accept", HeaderValue::from_static(accept));
    let mut found = Vec::new();
    let outcome: Result<()> = async {
        signal.check()?;
        let response = fetch.send(request, signal).await?;
        found.extend(gateway_headers(&response.headers, source));
        if !response.is_ok() {
            let id = if (300..400).contains(&response.status) {
                "probe.redirect"
            } else {
                "probe.http-error"
            };
            found.push(evidence(id, source, NOT_SUCCESSFUL));
            return Ok(());
        }
        let bytes = read_bounded(response, signal).await?;
        match kind {
            Kind::Status => found.extend(gateway_status(&bytes, source)),
            Kind::Page => found.extend(gateway_branding(&bytes, source)),
            Kind::Asset => found.extend(gateway_asset(&bytes, source)),
        }
        Ok(())
    }
    .await;
    if outcome.is_err() {
        let id = if signal.is_aborted() {
            "probe.cancelled"
        } else {
            "probe.unavailable"
        };
        found.push(evidence(id, source, UNAVAILABLE));
    }
    found
}

fn unknown(found: GatewayEvidence) -> ProviderGatewayInspection {
    ProviderGatewayInspection {
        gateway: GatewayKind::Unknown,
        confidence: GatewayConfidence::Unknown,
        evidence: vec![found],
        checked_at: now_iso(),
    }
}

async fn inspect(base_url: String, options: GatewayDetectionOptions) -> ProviderGatewayInspection {
    let checked_at = now_iso();
    let Some(targets) = probes(&base_url) else {
        return unknown(evidence(
            "probe.invalid-url",
            "configuration",
            "Enter an HTTP URL without embedded credentials to inspect the provider.",
        ));
    };
    let fetch = options.fetch.map_or_else(
        || {
            create_provider_fetch(ProviderFetchOptions {
                http_errors: HttpErrors::Answer,
                ..Default::default()
            })
        },
        Ok,
    );
    let Ok(fetch) = fetch else {
        return unknown(evidence("probe.unavailable", "configuration", UNAVAILABLE));
    };
    let signal = options.signal.with_timeout(DEADLINE);
    let found = join_all(
        targets
            .iter()
            .map(|(url, kind)| probe(fetch.as_ref(), url, *kind, &signal)),
    )
    .await;
    let found: Vec<GatewayEvidence> = found.into_iter().flatten().collect();
    let (gateway, confidence) = classify_gateway(&found);
    ProviderGatewayInspection {
        gateway,
        confidence,
        evidence: found,
        checked_at,
    }
}

/// Probes the address without credentials and never follows a redirect.
pub fn inspect_provider_gateway(
    base_url: &str,
    options: GatewayDetectionOptions,
) -> BoxFuture<'static, ProviderGatewayInspection> {
    Box::pin(inspect(base_url.to_owned(), options))
}
