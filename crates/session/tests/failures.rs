//! What the interface learns of a failed run.

use fl_base::Error;
use fl_base::error::LimitKind;
use fl_events::EventKind;
use fl_provider_wire::{Origin, ProviderError, TransportReason};
use fl_session::failure_event;

#[test]
fn a_limit_that_ends_a_run_keeps_what_the_provider_said() {
    let refused = ProviderError {
        status: Some(402),
        provider_code: Some("insufficient_quota".into()),
        limit_kind: Some(LimitKind::Billing),
        ..ProviderError::new(Origin::Transport(TransportReason::Http))
    }
    .error("No credit left");
    let ended = Error::limit("No credit left", LimitKind::Billing, None).with_source(refused);
    let EventKind::Error(event) = failure_event("chat", &ended).kind else {
        panic!("an error event");
    };
    assert_eq!(event.reason.as_deref(), Some("limit_billing"));
    assert_eq!(event.status, Some(402));
    assert_eq!(event.provider_code.as_deref(), Some("insufficient_quota"));
}

#[test]
fn a_provider_without_its_key_is_named_for_the_settings() {
    let error = Error::missing_key("openai", "OPENAI_API_KEY");
    let EventKind::Error(event) = failure_event("chat", &error).kind else {
        panic!("an error event");
    };
    assert_eq!(event.reason.as_deref(), Some("missing_api_key"));
}
