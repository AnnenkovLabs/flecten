//! Calls to the ChatGPT backend outside the chat stream: usage, models, dictation.

use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_provider_wire::{
    Bytes, HeaderMap, HttpErrors, HttpRequest, HttpResponse, Method, ProviderFetchOptions,
    Redirect, create_provider_fetch,
};
use futures_util::future::join_all;

use super::account::account_headers;
use super::limits::read_usage_limit;
use super::pool::{ChatGptPool, SIGN_IN_MESSAGE};
use super::store::StoredAccount;

/// Answers after which a call tries the next account.
const NEXT_ACCOUNT: [u16; 4] = [401, 402, 403, 429];
const USAGE_TIMEOUT: Duration = Duration::from_secs(10);

/// One call, without the headers of an account.
#[derive(Debug, Clone, Default)]
pub struct ChatGptCall {
    pub method: Method,
    pub headers: HeaderMap,
    pub body: Option<Bytes>,
}

async fn send_once(
    url: &str,
    call: &ChatGptCall,
    account: &StoredAccount,
    proxy: Option<String>,
    signal: &Abort,
) -> Result<HttpResponse> {
    let fetch = create_provider_fetch(ProviderFetchOptions {
        http_errors: HttpErrors::Answer,
        proxy,
        ..ProviderFetchOptions::default()
    })?;
    let mut headers = call.headers.clone();
    headers.extend(account_headers(account));
    let request = HttpRequest {
        method: call.method.clone(),
        url: url.to_owned(),
        headers,
        body: call.body.clone(),
        redirect: Redirect::Refuse,
    };
    fetch.send(request, signal).await
}

impl ChatGptPool {
    /// One call with the account's token, renewed and repeated once if it is refused.
    async fn send_as(
        &self,
        account: StoredAccount,
        path: &str,
        call: &ChatGptCall,
        signal: &Abort,
    ) -> Result<HttpResponse> {
        let url = self.api_url(path);
        let response = send_once(&url, call, &account, self.proxy(), signal).await?;
        if response.status != 401 {
            return Ok(response);
        }
        match self.refresh(account).await? {
            Some(renewed) => send_once(&url, call, &renewed, self.proxy(), signal).await,
            None => Ok(response),
        }
    }

    /// A call to the backend, `path` relative to it, on the first account that accepts it.
    pub fn request(
        &self,
        path: &str,
        call: ChatGptCall,
        signal: &Abort,
        prefer: Option<&str>,
    ) -> BoxFuture<'static, Result<HttpResponse>> {
        let pool = self.clone();
        let path = path.to_owned();
        let signal = signal.clone();
        let prefer = prefer.map(str::to_owned);
        Box::pin(async move {
            let mut last = None;
            let mut failure = None;
            for candidate in pool.candidates(prefer.as_deref()) {
                let account = match pool.fresh(candidate).await {
                    Ok(Some(account)) => account,
                    Ok(None) => continue,
                    Err(error) => {
                        failure.get_or_insert(error);
                        continue;
                    }
                };
                let response = pool.send_as(account, &path, &call, &signal).await?;
                if !NEXT_ACCOUNT.contains(&response.status) {
                    return Ok(response);
                }
                last = Some(response);
            }
            last.ok_or_else(|| failure.unwrap_or_else(|| Error::invalid(SIGN_IN_MESSAGE)))
        })
    }

    async fn usage(&self, account: StoredAccount) -> Result<()> {
        let signal = Abort::timeout(USAGE_TIMEOUT);
        let id = account.id.clone();
        let Some(fresh) = self.fresh(account).await? else {
            return Ok(());
        };
        let call = ChatGptCall::default();
        let response = self.send_as(fresh, "wham/usage", &call, &signal).await?;
        if !response.is_ok() {
            return Ok(());
        }
        let payload = fl_base::json::parse(&response.text().await?)?;
        if let Some(limit) = read_usage_limit(&payload, now_ms())? {
            self.set_limit(&id, limit);
        }
        Ok(())
    }

    /// Asks every account for its usage, at most once a minute. A failed one keeps what is known.
    pub fn refresh_usage(&self) -> BoxFuture<'static, ()> {
        let pool = self.clone();
        Box::pin(async move {
            pool.reload().await;
            let accounts = pool.candidates(None);
            if accounts.is_empty() || !pool.take_usage_turn() {
                return;
            }
            join_all(accounts.into_iter().map(|account| pool.usage(account))).await;
        })
    }
}
