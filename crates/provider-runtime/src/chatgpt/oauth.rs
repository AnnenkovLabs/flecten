//! The sign-in in the browser: PKCE with a callback on this computer.

use std::net::TcpListener;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{StatusCode, Uri};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::hash::{random_bytes, sha256};
use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Result};
use url::form_urlencoded;

use super::store::StoredAccount;
use super::tokens::{CLIENT_ID, exchange, refused};

/// The redirect addresses registered for this client.
const PORTS: [u16; 2] = [1455, 1457];
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Stores a new account after the browser came back.
pub type ChatGptLoginComplete =
    Box<dyn FnOnce(StoredAccount, Abort) -> BoxFuture<'static, Result<()>> + Send>;

/// A sign-in waiting for the browser.
pub(super) struct LoginFlow {
    pub url: String,
    cancelled: Abort,
}

impl LoginFlow {
    pub(super) fn cancel(&self) {
        self.cancelled.cancel();
    }
}

type Finished = Box<dyn FnOnce(Option<String>) + Send>;

struct Callback {
    auth_base: String,
    proxy: Option<String>,
    redirect: String,
    verifier: String,
    cancelled: Abort,
    /// Ends the server once the answer has left.
    stop: Abort,
    /// Taken by the first request with the right state.
    pending: Mutex<Option<(String, ChatGptLoginComplete, Finished)>>,
}

fn settle(cancelled: &Abort, finished: Finished, outcome: Result<()>) {
    if !cancelled.is_aborted() {
        finished(
            outcome
                .err()
                .map(|error| redact(&error.message).into_owned()),
        );
    }
}

async fn callback(
    State(flow): State<Arc<Callback>>,
    uri: Uri,
    RawQuery(query): RawQuery,
) -> (StatusCode, &'static str) {
    if uri.path() != "/auth/callback" {
        return (StatusCode::NOT_FOUND, "Not found");
    }
    let params: Vec<(String, String)> =
        form_urlencoded::parse(query.unwrap_or_default().as_bytes())
            .into_owned()
            .collect();
    let param = |name: &str| {
        let found = params.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    };
    let taken = {
        let mut pending = flow.pending.lock().unwrap_or_else(PoisonError::into_inner);
        pending.take_if(|(state, ..)| param("state") == Some(state.as_str()))
    };
    let Some((_, complete, finished)) = taken else {
        return (StatusCode::BAD_REQUEST, "Invalid OAuth state");
    };
    let account = match param("code").filter(|code| !code.is_empty()) {
        Some(code) if param("error").is_none() => {
            let (base, proxy) = (&flow.auth_base, flow.proxy.clone());
            let (redirect, verifier) = (&flow.redirect, &flow.verifier);
            exchange(base, proxy, code, redirect, verifier, &flow.cancelled).await
        }
        _ => Err(refused(
            param("error_description")
                .or_else(|| param("error"))
                .unwrap_or("Sign-in was declined."),
        )),
    };
    flow.stop.cancel();
    match account {
        Ok(account) => {
            let cancelled = flow.cancelled.clone();
            let done = complete(account, cancelled.clone());
            fl_base::task::spawn(
                "chatgpt sign-in",
                Box::pin(async move {
                    let outcome = done.await;
                    settle(&cancelled, finished, outcome);
                }),
            );
            (
                StatusCode::OK,
                "Sign-in complete. You may close this tab and return to Flecten.",
            )
        }
        Err(error) => {
            settle(&flow.cancelled, finished, Err(error));
            (
                StatusCode::BAD_REQUEST,
                "Sign-in failed. Return to Flecten and try again.",
            )
        }
    }
}

fn listen() -> Result<tokio::net::TcpListener> {
    PORTS
        .iter()
        .find_map(|&port| {
            let listener = TcpListener::bind(("127.0.0.1", port)).ok()?;
            listener.set_nonblocking(true).ok()?;
            tokio::net::TcpListener::from_std(listener).ok()
        })
        .ok_or_else(|| {
            refused(format!(
                "Sign-in needs local port {} or {}, and both are in use. Close the program using them and try again.",
                PORTS[0], PORTS[1]
            ))
        })
}

fn secret<const N: usize>() -> String {
    URL_SAFE_NO_PAD.encode(random_bytes::<N>())
}

/// One browser sign-in. `finished` gets the error of a failed one and is not called after
/// `cancel`. Needs a tokio runtime.
pub(super) fn start_login(
    auth_base: &str,
    proxy: Option<String>,
    complete: ChatGptLoginComplete,
    finished: Finished,
) -> Result<LoginFlow> {
    let verifier = secret::<64>();
    let state = secret::<32>();
    let listener = listen()?;
    let port = listener.local_addr()?.port();
    let redirect = format!("http://127.0.0.1:{port}/auth/callback");
    let challenge = URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()));
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("response_type", "code")
        .append_pair("client_id", CLIENT_ID)
        .append_pair("redirect_uri", &redirect)
        .append_pair("scope", "openid profile email offline_access")
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("id_token_add_organizations", "true")
        .append_pair("codex_cli_simplified_flow", "true")
        .append_pair("originator", "flecten")
        // Asks again, so that a second account can be chosen.
        .append_pair("prompt", "login")
        .finish();
    let url = format!("{auth_base}/oauth/authorize?{query}");
    let cancelled = Abort::new();
    let flow = Arc::new(Callback {
        auth_base: auth_base.to_owned(),
        proxy,
        redirect,
        verifier,
        cancelled: cancelled.clone(),
        stop: Abort::new(),
        pending: Mutex::new(Some((state, complete, finished))),
    });
    let app = Router::new()
        .fallback(callback)
        .with_state(Arc::clone(&flow));
    let server = axum::serve(listener, app).with_graceful_shutdown({
        let stop = flow.stop.cancelled();
        async move {
            stop.await;
        }
    });
    let stopped = cancelled.cancelled();
    fl_base::task::spawn(
        "chatgpt sign-in server",
        Box::pin(async move {
            let serve = async move { server.await };
            tokio::pin!(serve);
            let waiting = tokio::select! {
                _ = &mut serve => false,
                _ = stopped => false,
                () = tokio::time::sleep(LOGIN_TIMEOUT) => true,
            };
            if !waiting {
                return;
            }
            let late = flow
                .pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            match late {
                Some((_, _, finished)) => {
                    let error = refused("Sign-in timed out. Try again.");
                    settle(&flow.cancelled, finished, Err(error));
                }
                // The browser came back just in time: its answer still has to leave.
                None => drop(serve.await),
            }
        }),
    );
    Ok(LoginFlow { url, cancelled })
}
