//! Looking for a model list at the addresses a provider may serve it from.

use std::time::Duration;

use fl_base::Abort;
use fl_base::json::JsonObject;
use fl_config::Protocol;
use fl_provider_wire::{HeaderMap, ProviderFetch, endpoint};
use indexmap::IndexSet;

use crate::discovery_models::list_items;
use crate::fetch::{Reply, get_json};

pub(crate) struct Scan {
    pub base_url: String,
    pub items: Vec<JsonObject>,
}

/// Where to send requests and how.
pub(crate) struct Target<'a> {
    pub fetch: &'a dyn ProviderFetch,
    pub signal: &'a Abort,
    pub timeout: Duration,
}

/// What asking a list of addresses came to.
pub(crate) struct Outcome {
    pub found: Option<Scan>,
    /// The HTTP statuses of refusals, in the order asked.
    pub statuses: Vec<u16>,
    /// The refusal that decides the error; a later readable answer clears it.
    pub last_status: Option<u16>,
    /// What went wrong last.
    pub last_error: String,
}

/// Anthropic pages by 20 and Gemini by 50, so both are asked for their largest page.
// shortcut: one page of 1000, follow `has_more` and `nextPageToken` once a list is longer.
fn list_url(base: &str, protocol: Protocol) -> String {
    match protocol {
        Protocol::AnthropicMessages => endpoint(base, "/v1/models?limit=1000"),
        Protocol::Gemini => format!("{base}/models?pageSize=1000"),
        _ => endpoint(base, "/models"),
    }
}

/// The first address that answers with a list that is not empty.
pub(crate) async fn scan(
    target: &Target<'_>,
    bases: &IndexSet<String>,
    protocol: Protocol,
    headers: &HeaderMap,
) -> Outcome {
    let mut outcome = Outcome {
        found: None,
        statuses: Vec::new(),
        last_status: None,
        last_error: String::new(),
    };
    for base in bases.iter().filter(|base| !base.is_empty()) {
        let url = list_url(base, protocol);
        let reply = get_json(
            target.fetch,
            &url,
            headers,
            None,
            target.timeout,
            target.signal,
        );
        let reply = reply.await;
        if let Reply::Json(_) = reply {
            outcome.last_status = None;
        }
        match reply {
            Reply::Json(body) => match list_items(body, protocol) {
                Some(items) if !items.is_empty() => {
                    outcome.found = Some(Scan {
                        base_url: base.clone(),
                        items,
                    });
                    break;
                }
                Some(_) => {
                    "the models endpoint returned an empty list".clone_into(&mut outcome.last_error)
                }
                None => {
                    outcome.last_error = format!(
                        "{} discovery returned an unexpected response schema",
                        protocol.as_str()
                    );
                }
            },
            Reply::Refused { status, detail } => {
                outcome.statuses.push(status);
                outcome.last_status = Some(status);
                outcome.last_error = detail;
            }
            Reply::Failed(message) => outcome.last_error = message,
        }
    }
    outcome
}
