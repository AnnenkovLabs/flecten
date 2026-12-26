//! Discovery when the protocol is known.

use std::time::Duration;

use fl_base::error::codes;
use fl_base::{Error, Result};
use fl_config::Protocol;
use fl_provider_wire::{Origin, ProviderError, TransportReason, normalize_base_url};
use indexmap::IndexSet;

use crate::discovery::DiscoverInput;
use crate::fetch_headers::auth_headers;
use crate::scan::{Scan, Target, scan};

const TIMEOUT: Duration = Duration::from_secs(20);

fn candidates(base_url: &str, protocol: Protocol) -> IndexSet<String> {
    let base = normalize_base_url(base_url);
    let mut output = IndexSet::from([base.clone()]);
    match protocol {
        Protocol::Gemini => {
            if !["/v1", "/v1beta", "/v1alpha"]
                .iter()
                .any(|s| base.ends_with(s))
            {
                output.insert(format!("{base}/v1beta"));
            }
        }
        Protocol::AnthropicMessages => {
            if let Some(root) = base.strip_suffix("/v1") {
                output.insert(root.to_owned());
            }
        }
        _ => {
            if !base.ends_with("/v1") {
                output.insert(format!("{base}/v1"));
            }
        }
    }
    output
}

/// The status of a refusal stays readable, so a wrong key is told from a wrong address.
pub(crate) fn transport_failure(message: String, status: Option<u16>, retryable: bool) -> Error {
    let reason = if status.is_some() {
        TransportReason::Http
    } else {
        TransportReason::Network
    };
    ProviderError {
        status,
        retryable,
        ..ProviderError::new(Origin::Transport(reason))
    }
    .error(message)
}

pub(crate) async fn discover_explicit(
    input: &DiscoverInput,
    protocol: Protocol,
    fetch: &dyn fl_provider_wire::ProviderFetch,
) -> Result<Scan> {
    let headers = auth_headers(protocol, input.api_key.as_deref(), &input.headers)?;
    let target = Target {
        fetch,
        signal: &input.signal,
        timeout: TIMEOUT,
    };
    let bases = candidates(&input.base_url, protocol);
    let outcome = scan(&target, &bases, protocol, &headers).await;
    input.signal.check()?;
    if let Some(found) = outcome.found {
        return Ok(found);
    }
    let message = format!(
        "cannot read models from {}: {}",
        input.base_url, outcome.last_error
    );
    Err(match outcome.last_status {
        // An answer outside 200..300 decides; a readable answer of the wrong shape does not.
        Some(status) if status >= 300 => {
            transport_failure(message, Some(status), status == 429 || status >= 500)
        }
        _ => Error::new(codes::PROVIDER_FAILED, message),
    })
}
