//! The sign-in of one server: started by the person, renewed in the background.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::redact::redact;
use fl_base::{BoxFuture, Error, Result, task};
use fl_config::{McpHttpServerConfig, McpServerConfig};
use fl_proto::mcp::McpProblem;
use fl_proto::str_enum;
use futures_util::future::Shared;
use serde::Serialize;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::callback::Page;
use super::flow::Flow;
use super::grant::request_tokens;
use super::http::{Http, failed};
use super::saved::Saved;
use super::{McpChallenge, McpSecureStore};
use crate::problem::mcp_problem;
use crate::view::McpSignIn;

str_enum!(McpAuthorizationState { Pending = "pending", Authorized = "authorized", Error = "error" });

/// How far a sign-in got.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpAuthorization {
    pub server: String,
    pub state: McpAuthorizationState,
    /// The page of the service, while the sign-in waits for the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Runs after the sign-in changed, to connect the server again.
pub type OnSignIn = Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>;

pub(super) type Refreshing = Shared<BoxFuture<'static, Result<Option<String>>>>;

#[derive(Default)]
pub(super) struct State {
    /// Counts sign-ins, so one that was given up changes nothing when it comes to an end.
    pub attempt: u64,
    pub flow: Option<Flow>,
    /// Ends when the port of the last page is free.
    pub port: Option<oneshot::Receiver<()>>,
    /// Ends the page for the browser and the time limit.
    stop: CancellationToken,
    status: Option<McpAuthorization>,
    problem: Option<McpProblem>,
    pub signed_in: bool,
    /// The service of the last tokens.
    pub issuer: Option<String>,
    pub challenge: McpChallenge,
    pub refreshing: Option<Refreshing>,
}

pub(super) struct Inner {
    id: String,
    pub config: McpHttpServerConfig,
    pub saved: Saved,
    connected: OnSignIn,
    state: Mutex<State>,
}

/// The sign-in of one server. Cloning gives another handle to it. Tokens never reach the window.
#[derive(Clone)]
pub struct McpOAuthClient(pub(super) Arc<Inner>);

impl McpOAuthClient {
    /// `store` holds the secrets of this server only.
    pub fn new(
        id: &str,
        config: McpHttpServerConfig,
        store: Arc<dyn McpSecureStore>,
        connected: OnSignIn,
    ) -> Self {
        Self(Arc::new(Inner {
            id: id.to_owned(),
            config,
            saved: Saved(store),
            connected,
            state: Mutex::default(),
        }))
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self) -> Option<McpAuthorization> {
        self.lock().status.clone()
    }

    /// Whether a saved token was found or written, and why the last sign-in could not begin.
    pub fn sign_in(&self) -> McpSignIn {
        let state = self.lock();
        McpSignIn {
            signed_in: state.signed_in,
            problem: state.problem.clone(),
        }
    }

    /// Looks for a saved sign-in, so a server that is off shows it too.
    pub fn look_up(&self) -> BoxFuture<'static, Result<()>> {
        let client = self.clone();
        Box::pin(async move { client.tokens().await.map(drop) })
    }

    fn message(&self, state: McpAuthorizationState) -> McpAuthorization {
        McpAuthorization {
            server: self.0.id.clone(),
            state,
            url: None,
            error: None,
        }
    }

    /// Starts a sign-in and gives the page to open.
    pub fn start(&self) -> BoxFuture<'static, Result<McpAuthorization>> {
        let client = self.clone();
        Box::pin(async move {
            client.cancel();
            let (attempt, stop, port) = {
                let mut state = client.lock();
                state.problem = None;
                state.status = None;
                (state.attempt, state.stop.clone(), state.port.take())
            };
            if let Some(port) = port {
                // Services often allow only the usual address, so its last page has to be gone.
                let _ = port.await;
            }
            let prepared = tokio::select! {
                () = stop.cancelled() => Err(Error::cancelled()),
                prepared = client.prepare(attempt, stop.clone()) => prepared,
            };
            let mut state = client.lock();
            if state.attempt != attempt {
                return Err(Error::cancelled());
            }
            match prepared {
                Ok((url, flow)) => {
                    let pending = McpAuthorization {
                        url: Some(url),
                        ..client.message(McpAuthorizationState::Pending)
                    };
                    state.flow = Some(flow);
                    state.status = Some(pending.clone());
                    Ok(pending)
                }
                Err(error) => {
                    let config = McpServerConfig::Http(client.0.config.clone());
                    state.problem = Some(mcp_problem(&error, &config, None));
                    state.end();
                    Err(error)
                }
            }
        })
    }

    /// Gives up a sign-in that is under way.
    pub fn cancel(&self) {
        self.lock().end();
    }

    pub(super) fn expire(&self, attempt: u64) {
        let mut state = self.lock();
        if state.attempt == attempt {
            state.end();
            state.status = Some(McpAuthorization {
                error: Some("Authorization timed out. Sign in again.".to_owned()),
                ..self.message(McpAuthorizationState::Error)
            });
        }
    }

    /// The browser came back.
    pub(super) async fn returned(self, parameters: HashMap<String, String>) -> Page {
        let (flow, attempt) = {
            let mut state = self.lock();
            let expected = |flow: &mut Flow| parameters.get("state") == Some(&flow.state);
            let Some(flow) = state.flow.take_if(expected) else {
                return Page::Unknown;
            };
            (flow, state.attempt)
        };
        let result = self.exchange(&flow, attempt, &parameters).await;
        let mut state = self.lock();
        if state.attempt != attempt {
            return Page::Failed;
        }
        state.end();
        match result {
            Ok(()) => {
                state.status = Some(self.message(McpAuthorizationState::Authorized));
                drop(state);
                let client = self.clone();
                task::spawn(
                    "mcp-signed-in",
                    Box::pin(async move {
                        if let Err(error) = (client.0.connected)().await {
                            client.lock().status = Some(client.failure(&error));
                        }
                    }),
                );
                Page::SignedIn
            }
            Err(error) => {
                state.status = Some(self.failure(&error));
                Page::Failed
            }
        }
    }

    fn failure(&self, error: &Error) -> McpAuthorization {
        let text = redact(&error.message).into_owned();
        McpAuthorization {
            error: Some(text),
            ..self.message(McpAuthorizationState::Error)
        }
    }

    async fn exchange(
        &self,
        flow: &Flow,
        attempt: u64,
        parameters: &HashMap<String, String>,
    ) -> Result<()> {
        let code = parameters.get("code").filter(|code| !code.is_empty());
        let (Some(code), None) = (code, parameters.get("error")) else {
            let reason = parameters
                .get("error_description")
                .or_else(|| parameters.get("error"));
            return Err(failed(
                reason.map_or("Authorization declined", String::as_str),
            ));
        };
        flow.check_issuer(parameters.get("iss").map(String::as_str))?;
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", &flow.verifier),
            ("redirect_uri", &flow.redirect),
        ];
        let http = Http::new(&self.0.config)?;
        let resource = flow.resource.as_deref();
        let tokens = request_tokens(&http, &flow.service, &flow.client, resource, &fields).await;
        let issuer = flow.service.issuer();
        let tokens = match tokens {
            Ok(tokens) => tokens,
            Err(error) => return Err(self.forgotten(issuer, error).await),
        };
        if self.lock().attempt != attempt {
            return Err(Error::cancelled());
        }
        self.save(tokens, issuer).await
    }

    /// Deletes the saved tokens and the registration.
    pub fn forget(&self) -> BoxFuture<'static, Result<()>> {
        let client = self.clone();
        Box::pin(async move {
            client.cancel();
            let issuer = client.lock().issuer.clone();
            client.0.saved.forget(issuer).await?;
            let mut state = client.lock();
            state.issuer = None;
            state.challenge = McpChallenge::default();
            state.status = None;
            state.problem = None;
            state.signed_in = false;
            Ok(())
        })
    }

    /// Forgets the sign-in, then connects again without it.
    pub fn sign_out(&self) -> BoxFuture<'static, Result<()>> {
        let client = self.clone();
        Box::pin(async move {
            client.forget().await?;
            (client.0.connected)().await
        })
    }
}

impl State {
    /// Ends the running sign-in, if there is one.
    fn end(&mut self) {
        self.attempt += 1;
        self.stop.cancel();
        self.stop = CancellationToken::new();
        self.flow = None;
        // Nobody waits any more.
        self.status
            .take_if(|status| status.state == McpAuthorizationState::Pending);
    }
}
