//! The tokens of a sign-in: read, renewed and saved.

use fl_base::time::now_ms;
use fl_base::{BoxFuture, Error, Result, task};
use futures_util::FutureExt;

use super::client::McpOAuthClient;
use super::discovery::discover;
use super::flow::scope_union;
use super::grant::{Tokens, is_refused, request_tokens};
use super::http::{Http, parse_url};
use super::saved::configured;
use super::{McpChallenge, TokenProvider};

impl McpOAuthClient {
    /// The tokens of the last sign-in with the service that gave them.
    pub(super) async fn tokens(&self) -> Result<Option<(String, Tokens)>> {
        let known = self.lock().issuer.clone();
        let issuer = match known {
            Some(issuer) => Some(issuer),
            None => self.0.saved.issuer().await?,
        };
        let issuer = issuer.unwrap_or_default();
        let tokens = self.0.saved.tokens(&issuer).await?;
        self.lock().signed_in = tokens.is_some();
        Ok(tokens.map(|tokens| (issuer, tokens)))
    }

    pub(super) async fn save(&self, tokens: Tokens, issuer: &str) -> Result<()> {
        self.0.saved.save_tokens(tokens, issuer).await?;
        let mut state = self.lock();
        state.issuer = Some(issuer.to_owned());
        state.signed_in = true;
        Ok(())
    }

    /// A service that no longer knows Flecten gets a new registration at the next sign-in.
    pub(super) async fn forgotten(&self, issuer: &str, error: Error) -> Error {
        if is_refused(&error, "invalid_client") && configured(&self.0.config).is_none() {
            // The error of the service says more than one of the store would.
            let _ = self.0.saved.forget_registration(issuer).await;
        }
        error
    }

    /// Only the refresh grant: this never registers and never starts a sign-in.
    async fn renew(self) -> Result<Option<String>> {
        if !self
            .tokens()
            .await?
            .is_some_and(|(_, tokens)| tokens.refresh_token.is_some())
        {
            return Ok(None);
        }
        let http = Http::new(&self.0.config)?;
        let described = self.lock().challenge.resource_metadata.clone();
        let service = discover(&http, described.as_ref()).await?;
        let issuer = service.issuer();
        // Looked up by issuer, so a refresh token never goes to another sign-in service.
        let before = self.0.saved.tokens(issuer).await?;
        let _lock = self.0.saved.0.renewal_lock().await?;
        let old = self.0.saved.tokens(issuer).await?;
        // Another process renewed them or signed out while this one waited.
        if old != before {
            return Ok(old.map(|tokens| tokens.access_token));
        }
        let client = match configured(&self.0.config) {
            Some(client) => Some(client),
            None => self.0.saved.registration(issuer).await?,
        };
        let (Some(old), Some(client)) = (old, client) else {
            return Ok(None);
        };
        let Some(refresh) = &old.refresh_token else {
            return Ok(None);
        };
        let resource = service.resource(&parse_url(&self.0.config.url)?)?;
        let fields = [("grant_type", "refresh_token"), ("refresh_token", refresh)];
        let mut next = match request_tokens(&http, &service, &client, resource, &fields).await {
            Ok(next) => next,
            Err(error) => {
                let error = self.forgotten(issuer, error).await;
                let refused =
                    is_refused(&error, "invalid_grant") || is_refused(&error, "invalid_client");
                return if refused { Ok(None) } else { Err(error) };
            }
        };
        // A sign-out or a new sign-in that came meanwhile wins.
        let now = self.0.saved.tokens(issuer).await?;
        if now.as_ref() != Some(&old) {
            return Ok(now.map(|tokens| tokens.access_token));
        }
        // What the answer leaves out stays as it was.
        next.refresh_token = next.refresh_token.or(old.refresh_token);
        next.scope = next.scope.or(old.scope);
        let token = next.access_token.clone();
        self.save(next, issuer).await?;
        Ok(Some(token))
    }

    /// Everything that a new sign-in should ask for.
    pub(super) async fn wanted_scope(&self) -> Result<Option<String>> {
        let configured = self
            .0
            .config
            .oauth
            .as_ref()
            .map(|oauth| oauth.scopes.join(" "));
        if let Some(scope) = configured.filter(|scope| !scope.is_empty()) {
            return Ok(Some(scope));
        }
        let saved = self.tokens().await?.and_then(|(_, tokens)| tokens.scope);
        let asked = self.lock().challenge.scope.clone();
        Ok(scope_union(&[asked, saved]))
    }
}

impl TokenProvider for McpOAuthClient {
    fn token(&self) -> BoxFuture<'static, Result<Option<String>>> {
        let client = self.clone();
        Box::pin(async move {
            let Some((_, tokens)) = client.tokens().await? else {
                return Ok(None);
            };
            if tokens.expires_at.is_some_and(|at| at <= now_ms() as f64) {
                return client.refresh().await;
            }
            Ok(Some(tokens.access_token))
        })
    }

    /// Calls that come while a renewal runs share it: a refresh token often works only once.
    fn refresh(&self) -> BoxFuture<'static, Result<Option<String>>> {
        let mut state = self.lock();
        let running = state
            .refreshing
            .as_ref()
            .filter(|running| running.peek().is_none());
        if let Some(running) = running {
            return Box::pin(running.clone());
        }
        // It goes on when nobody waits, so the new tokens are always saved.
        let renewal = task::detached("mcp-token", Box::pin(self.clone().renew())).shared();
        state.refreshing = Some(renewal.clone());
        Box::pin(renewal)
    }

    fn challenge(&self, challenge: McpChallenge) {
        let mut state = self.lock();
        let described = challenge
            .resource_metadata
            .or(state.challenge.resource_metadata.take());
        state.challenge = McpChallenge {
            scope: challenge.scope,
            resource_metadata: described,
        };
    }
}
