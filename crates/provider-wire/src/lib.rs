//! The wire to a model provider: HTTP with its limits and retries, server-sent events, the errors
//! that decisions are made on, receipts, and the way from a failing model to its fallback.

mod address;
mod attempt;
mod emit;
mod error;
mod failover;
mod http;
mod limit_windows;
mod number;
mod output_issue;
mod rate_limit;
mod response;
mod runtime;
mod sse;
mod stream_end;
mod stream_error;
mod transport;

pub use address::{endpoint, normalize_base_url};
pub use attempt::{AttemptTarget, provider_attempt};
pub use emit::{Emitter, model_stream};
pub use error::{FailureKind, Origin, ProviderError, TransportReason};
pub use failover::{
    FailoverOptions, FailoverProvider, FailoverTargets, build_failover_plan, failure_kind,
    provider_failure,
};
pub use http::{PostOptions, post_stream, retry_delay};
pub use number::parse_retry_after;
pub use output_issue::{OutputIssue, output_error, output_issue, tool_argument_object};
pub use rate_limit::{
    QuotaScope, RateLimitState, clear_provider_rate_limits, parse_rate_limit, provider_error_code,
    rate_limit_delay, record_rate_limit,
};
pub use response::{response_error, response_label};
pub use runtime::{ActiveProvider, ProviderRuntime};
pub use sse::{SseMessage, parse_sse};
pub use stream_end::{
    Refusal, stream_blocked, stream_error, stream_failed, stream_incomplete, stream_interrupted,
    stream_refused,
};
pub use stream_error::{StreamFailure, is_context_overflow, read_stream_failure};
pub use transport::{
    ByteStream, ClientSettings, HttpErrors, HttpRequest, HttpResponse, ProviderFetch,
    ProviderFetchOptions, Redirect, USER_AGENT, create_provider_fetch, http_client,
    is_secret_header, merge_headers, sanitize_body,
};

pub use bytes::Bytes;
pub use reqwest::Method;
pub use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
