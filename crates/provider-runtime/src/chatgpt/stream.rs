//! The Responses adapter on the active account. A request that has produced nothing yet moves to
//! another account on its own, so the chat never sees the dead one.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use fl_base::error::LimitKind;
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_ports::{ModelStream, OnRateLimit};
use fl_provider_protocols::{Warn, create_openai_responses};
use fl_provider_wire::{
    Emitter, FailureKind, HttpRequest, HttpResponse, Origin, ProviderError, ProviderFetch,
    ProviderRuntime, Redirect, TransportReason, model_stream, stream_error,
};
use futures_util::StreamExt;

use super::account::account_headers;
use super::pool::{ChatGptPool, SIGN_IN_MESSAGE};
use super::store::StoredAccount;

/// Usage headers go to the pool only: with credits an account goes past 100% and still answers.
struct Observed {
    base: Arc<dyn ProviderFetch>,
    pool: ChatGptPool,
    id: String,
}

impl ProviderFetch for Observed {
    fn send(
        &self,
        mut request: HttpRequest,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<HttpResponse>> {
        request.redirect = Redirect::Refuse;
        let answer = self.base.send(request, signal);
        let (pool, id) = (self.pool.clone(), self.id.clone());
        Box::pin(async move {
            let mut response = answer.await?;
            pool.observe(&id, &response.headers);
            if response.is_ok() {
                let hidden: Vec<_> = response
                    .headers
                    .keys()
                    .filter(|name| name.as_str().starts_with("x-codex-"))
                    .cloned()
                    .collect();
                for name in hidden {
                    response.headers.remove(name);
                }
            }
            Ok(response)
        })
    }
}

fn account_runtime(
    base: &ProviderRuntime,
    pool: &ChatGptPool,
    account: &StoredAccount,
) -> ProviderRuntime {
    ProviderRuntime {
        provider_id: format!("{}:{}", base.provider_id, account.id),
        base_url: pool.codex_url(),
        api_key: Some(account.access_token.clone()),
        account: Some(account.id.clone()),
        headers: account_headers(account),
        fetch: Arc::new(Observed {
            base: Arc::clone(&base.fetch),
            pool: pool.clone(),
            id: account.id.clone(),
        }),
        ..base.clone()
    }
}

/// The status of a refusal and the usage limit that ends this account for now.
fn failure_of(error: &Error) -> (Option<u16>, Option<(LimitKind, Option<i64>)>) {
    let Some(detail) = ProviderError::of(error)
        .filter(|detail| matches!(detail.origin, Origin::Transport(_) | Origin::Stream(_)))
    else {
        return (None, None);
    };
    // 402 and 403 refuse this request without saying when the account is free again.
    let refused = matches!(detail.status, Some(402 | 403));
    let limit = detail
        .limit_kind
        .filter(|kind| {
            !refused
                && matches!(
                    kind,
                    LimitKind::FiveHour | LimitKind::Weekly | LimitKind::Billing
                )
        })
        .map(|kind| (kind, detail.reset_at));
    (detail.status, limit)
}

/// What to report when no account can take the request.
fn exhausted(pool: &ChatGptPool, failure: Option<Error>) -> Error {
    let Some((until, kind)) = pool.soonest_reset() else {
        return failure.unwrap_or_else(|| Error::invalid(SIGN_IN_MESSAGE));
    };
    let wait = u64::try_from(until - now_ms()).unwrap_or_default();
    let detail = ProviderError {
        status: Some(429),
        limit_kind: Some(kind),
        reset_at: Some(until),
        retry_after: Some(Duration::from_millis(wait)),
        // Without an earlier failure nothing left this computer.
        requested: failure.is_some(),
        ..ProviderError::new(Origin::Transport(TransportReason::Http))
    };
    let error = detail.error("Every ChatGPT account reached its usage limit.");
    match failure {
        Some(cause) => error.with_source(cause),
        None => error,
    }
}

struct Call {
    pool: ChatGptPool,
    base: ProviderRuntime,
    warn: Warn,
    request: ModelRequest,
    signal: Abort,
    on_rate_limit: Option<OnRateLimit>,
}

impl Call {
    async fn run(self, events: Emitter) -> Result<()> {
        let mut refused = HashSet::new();
        let mut renewed = HashSet::new();
        let mut failure = None;
        let mut has_output = false;
        loop {
            self.signal.check()?;
            let Some(account) = self.pool.lease(refused.clone()).await? else {
                return Err(exhausted(&self.pool, failure));
            };
            let runtime = account_runtime(&self.base, &self.pool, &account);
            let adapter = create_openai_responses(runtime, Arc::clone(&self.warn));
            let mut stream = adapter.stream(
                self.request.clone(),
                self.signal.clone(),
                self.on_rate_limit.clone(),
            );
            let error = loop {
                match stream.next().await {
                    None => return Ok(()),
                    Some(Err(error)) => break error,
                    Some(Ok(event)) => {
                        has_output |= !matches!(
                            event,
                            ModelEvent::Response { .. } | ModelEvent::Usage { .. }
                        );
                        events.emit(event);
                        // Hands the event on before the next one is read.
                        tokio::task::yield_now().await;
                    }
                }
            };
            if self.signal.is_aborted() {
                return Err(error);
            }
            let (status, limit) = failure_of(&error);
            if let Some((kind, reset_at)) = limit {
                self.pool.limit(&account.id, reset_at, kind);
                refused.insert(account.id);
                if !has_output {
                    failure = Some(error);
                    continue;
                }
                // Part of the answer is out: the turn restarts, and starts on the next account.
                if self.pool.lease(refused.clone()).await?.is_none() {
                    return Err(error);
                }
                let message = "ChatGPT usage limit reached; continuing on another account.";
                return Err(stream_error(FailureKind::Network, message).with_source(error));
            }
            if has_output {
                return Err(error);
            }
            match status {
                Some(401) if !renewed.contains(&account.id) => {
                    renewed.insert(account.id.clone());
                    self.pool.refresh(account).await?;
                }
                Some(401..=403) => {
                    self.pool.rest(&account.id);
                    refused.insert(account.id);
                }
                _ => return Err(error),
            }
            failure = Some(error);
        }
    }
}

/// The answer to `request` from whichever account can give it.
pub(crate) fn chatgpt_stream(
    pool: ChatGptPool,
    base: ProviderRuntime,
    warn: Warn,
    request: ModelRequest,
    signal: Abort,
    on_rate_limit: Option<OnRateLimit>,
) -> ModelStream {
    let call = Call {
        pool,
        base,
        warn,
        request,
        signal,
        on_rate_limit,
    };
    model_stream(Box::new(move |events| Box::pin(call.run(events))))
}
