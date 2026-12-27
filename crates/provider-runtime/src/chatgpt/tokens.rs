//! The token exchanges with the sign-in service and what a token says about its account.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::error::codes;
use fl_base::time::now_ms;
use fl_base::{Abort, Error, Result};
use fl_provider_wire::{
    Bytes, HeaderValue, HttpErrors, HttpRequest, HttpResponse, Origin, ProviderError,
    ProviderFetchOptions, Redirect, TransportReason, create_provider_fetch,
};
use serde::Deserialize;
use serde_json::{Value, json};
use url::form_urlencoded;

use super::store::StoredAccount;

pub(super) const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(15);
const REFRESH_TIMEOUT: Duration = Duration::from_secs(10);
const PERMANENT: [&str; 4] = [
    "refresh_token_expired",
    "refresh_token_reused",
    "refresh_token_invalidated",
    "invalid_grant",
];
const MAX_TOKEN: usize = 65_536;

#[derive(Default, Deserialize)]
struct Claims {
    email: Option<String>,
    exp: Option<f64>,
    #[serde(rename = "https://api.openai.com/profile")]
    profile: Option<Profile>,
    #[serde(rename = "https://api.openai.com/auth")]
    auth: Option<Auth>,
}

#[derive(Deserialize)]
struct Profile {
    email: Option<String>,
}

#[derive(Deserialize)]
struct Auth {
    chatgpt_account_id: String,
    chatgpt_plan_type: Option<String>,
    chatgpt_user_id: Option<String>,
    user_id: Option<String>,
}

/// A token's payload. The signature is not checked: the token came straight from the issuer.
/// Never fails, so that a renewal can still store its rotated token.
fn claims(token: &str) -> Claims {
    let payload = token.split('.').nth(1).unwrap_or_default();
    URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()
        .and_then(|bytes| fl_base::json::parse_as::<Claims>(&String::from_utf8_lossy(&bytes)).ok())
        .filter(|claims| {
            claims
                .auth
                .as_ref()
                .is_none_or(|auth| !auth.chatgpt_account_id.is_empty())
        })
        .unwrap_or_default()
}

fn expires_at(access_token: &str) -> f64 {
    claims(access_token)
        .exp
        .map_or_else(|| now_ms() as f64 + 3_600_000.0, |exp| exp * 1_000.0)
}

struct Identity {
    id: String,
    account_id: String,
    email: String,
    plan: String,
}

fn identity(id_token: &str) -> Option<Identity> {
    let parsed = claims(id_token);
    let auth = parsed.auth?;
    let user = auth.chatgpt_user_id.or(auth.user_id).unwrap_or_default();
    Some(Identity {
        id: format!("{}:{user}", auth.chatgpt_account_id),
        account_id: auth.chatgpt_account_id,
        email: parsed
            .email
            .or_else(|| parsed.profile.and_then(|profile| profile.email))
            .unwrap_or_default(),
        plan: auth.chatgpt_plan_type.unwrap_or_default(),
    })
}

async fn post_token(
    auth_base: &str,
    proxy: Option<String>,
    content_type: &'static str,
    body: String,
    signal: &Abort,
) -> Result<HttpResponse> {
    let fetch = create_provider_fetch(ProviderFetchOptions {
        http_errors: HttpErrors::Answer,
        proxy,
        ..ProviderFetchOptions::default()
    })?;
    let mut request = HttpRequest::post(&format!("{auth_base}/oauth/token"), Bytes::from(body));
    request
        .headers
        .insert("content-type", HeaderValue::from_static(content_type));
    request.redirect = Redirect::Refuse;
    fetch.send(request, signal).await
}

async fn read_json(response: HttpResponse) -> Result<Value> {
    fl_base::json::parse(&response.text().await?)
}

fn token(value: &Value, name: &str) -> Result<Option<String>> {
    match value.get(name) {
        None => Ok(None),
        Some(Value::String(token)) if !token.is_empty() && token.len() <= MAX_TOKEN => {
            Ok(Some(token.clone()))
        }
        Some(_) => Err(unreadable()),
    }
}

fn unreadable() -> Error {
    Error::new(
        codes::PROVIDER_FAILED,
        "ChatGPT sent an unreadable sign-in answer.",
    )
}

pub(super) fn refused(message: impl Into<String>) -> Error {
    Error::new(codes::PROVIDER_FAILED, message)
}

pub(super) async fn exchange(
    auth_base: &str,
    proxy: Option<String>,
    code: &str,
    redirect: &str,
    verifier: &str,
    signal: &Abort,
) -> Result<StoredAccount> {
    let body = form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("client_id", CLIENT_ID)
        .append_pair("code", code)
        .append_pair("redirect_uri", redirect)
        .append_pair("code_verifier", verifier)
        .finish();
    let signal = signal.with_timeout(EXCHANGE_TIMEOUT);
    let kind = "application/x-www-form-urlencoded;charset=UTF-8";
    let response = post_token(auth_base, proxy, kind, body, &signal).await?;
    if !response.is_ok() {
        let status = response.status;
        return Err(refused(format!("ChatGPT refused the sign-in ({status}).")));
    }
    let tokens = read_json(response).await?;
    let required = |name| token(&tokens, name)?.ok_or_else(unreadable);
    let who = identity(&required("id_token")?)
        .ok_or_else(|| refused("This sign-in has no ChatGPT account."))?;
    let access_token = required("access_token")?;
    Ok(StoredAccount {
        id: who.id,
        account_id: who.account_id,
        email: who.email,
        plan: who.plan,
        expires_at: expires_at(&access_token),
        access_token,
        refresh_token: required("refresh_token")?,
        signed_out: None,
        priority: None,
    })
}

/// What a renewal changed.
#[derive(Default)]
pub(super) struct Renewal {
    identity: Option<(String, String)>,
    access: Option<(String, f64)>,
    refresh: Option<String>,
}

impl Renewal {
    pub(super) fn apply(self, account: &mut StoredAccount) {
        if let Some((email, plan)) = self.identity {
            account.email = email;
            account.plan = plan;
        }
        if let Some((access, expires_at)) = self.access {
            account.access_token = access;
            account.expires_at = expires_at;
        }
        if let Some(refresh) = self.refresh {
            account.refresh_token = refresh;
        }
    }
}

pub(super) enum RefreshReply {
    Renewed(Renewal),
    /// A refusal that will not heal.
    Refused(Option<String>),
}

/// Asks for new tokens. A refusal that may pass later is an error.
pub(super) async fn refresh_tokens(
    auth_base: &str,
    proxy: Option<String>,
    refresh_token: &str,
) -> Result<RefreshReply> {
    let body = fl_base::json::stringify(&json!({
        "grant_type": "refresh_token",
        "client_id": CLIENT_ID,
        "refresh_token": refresh_token,
    }));
    let signal = Abort::timeout(REFRESH_TIMEOUT);
    let response = post_token(auth_base, proxy, "application/json", body, &signal)
        .await
        .map_err(|cause| {
            let detail = ProviderError {
                retryable: true,
                ..ProviderError::new(Origin::Transport(TransportReason::Network))
            };
            detail
                .error("Could not reach ChatGPT to renew the sign-in.")
                .with_source(cause)
        })?;
    if !response.is_ok() {
        let status = response.status;
        let body = read_json(response).await.unwrap_or_default();
        let error = body.get("error");
        let code = error
            .and_then(Value::as_str)
            .or_else(|| error?.get("code")?.as_str())
            .or_else(|| body.get("code")?.as_str())
            .map(str::to_owned);
        let permanent = code.as_deref().is_some_and(|c| PERMANENT.contains(&c));
        if status == 401 || permanent {
            return Ok(RefreshReply::Refused(code));
        }
        let detail = ProviderError {
            status: Some(status),
            retryable: true,
            ..ProviderError::new(Origin::Transport(TransportReason::Http))
        };
        return Err(detail.error(format!("ChatGPT could not renew the sign-in ({status}).")));
    }
    let tokens = read_json(response).await?;
    let who = token(&tokens, "id_token")?.and_then(|id| identity(&id));
    Ok(RefreshReply::Renewed(Renewal {
        identity: who.map(|who| (who.email, who.plan)),
        access: token(&tokens, "access_token")?.map(|access| {
            let expires = expires_at(&access);
            (access, expires)
        }),
        refresh: token(&tokens, "refresh_token")?,
    }))
}
