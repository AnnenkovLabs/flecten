//! The saved sign-in of one server: tokens and registration, bound to the service that gave them.

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::time::now_ms;
use fl_base::{Result, json};
use fl_config::McpHttpServerConfig;
use serde_json::Value;

use super::McpSecureStore;
use super::grant::{Registration, Tokens};
use super::http::failed;

const ISSUER: &str = "issuer";
const MAX_TOKEN: usize = 16_384;

pub(super) struct Saved(pub Arc<dyn McpSecureStore>);

/// The client id that the person entered.
pub(super) fn configured(config: &McpHttpServerConfig) -> Option<Registration> {
    let oauth = config.oauth.as_ref()?;
    Some(Registration {
        client_id: oauth.client_id.clone().filter(|id| !id.is_empty())?,
        client_secret: oauth
            .client_secret
            .clone()
            .filter(|secret| !secret.is_empty()),
        rest: JsonObject::new(),
    })
}

impl Saved {
    async fn read(&self, key: &str) -> Result<Option<Value>> {
        let Some(text) = self.0.get(key).await? else {
            return Ok(None);
        };
        let value = json::parse(&text);
        value
            .map(Some)
            .map_err(|_| failed("Invalid MCP OAuth credentials in secret storage"))
    }

    /// The service of the last sign-in.
    pub async fn issuer(&self) -> Result<Option<String>> {
        Ok(self
            .0
            .get(ISSUER)
            .await?
            .filter(|issuer| !issuer.is_empty()))
    }

    pub async fn tokens(&self, issuer: &str) -> Result<Option<Tokens>> {
        let saved = self.read(&format!("tokens.{issuer}")).await?;
        let tokens = saved.and_then(|saved| fl_base::json::from_value::<Tokens>(saved).ok());
        Ok(tokens.filter(|tokens| (1..=MAX_TOKEN).contains(&tokens.access_token.len())))
    }

    /// Saves tokens that were given just now.
    pub async fn save_tokens(&self, mut tokens: Tokens, issuer: &str) -> Result<()> {
        tokens.expires_at = tokens
            .expires_in
            .map(|seconds| (now_ms() as f64 + seconds * 1000.0).floor());
        tokens.issuer = Some(issuer.to_owned());
        let tokens = serde_json::to_string(&tokens)?;
        let entries = vec![
            (format!("tokens.{issuer}"), tokens),
            (ISSUER.to_owned(), issuer.to_owned()),
        ];
        self.0.set(entries).await
    }

    pub async fn registration(&self, issuer: &str) -> Result<Option<Registration>> {
        let saved = self.read(&format!("client.{issuer}")).await?;
        let client = saved.and_then(|saved| fl_base::json::from_value::<Registration>(saved).ok());
        Ok(client.filter(|client| !client.client_id.is_empty()))
    }

    pub async fn save_registration(&self, client: &Registration, issuer: &str) -> Result<()> {
        let mut client = client.clone();
        client.rest.insert(ISSUER.to_owned(), issuer.into());
        self.0
            .set(vec![(
                format!("client.{issuer}"),
                serde_json::to_string(&client)?,
            )])
            .await
    }

    pub async fn forget_registration(&self, issuer: &str) -> Result<()> {
        self.0.delete(&format!("client.{issuer}")).await
    }

    /// Deletes everything that belongs to `issuers` and to the last sign-in.
    pub async fn forget(&self, latest: Option<String>) -> Result<()> {
        let mut issuers = vec![
            latest.unwrap_or_default(),
            self.issuer().await?.unwrap_or_default(),
        ];
        issuers.dedup();
        for issuer in issuers {
            self.0.delete(&format!("tokens.{issuer}")).await?;
            self.forget_registration(&issuer).await?;
        }
        self.0.delete(ISSUER).await?;
        self.0.signed_out().await
    }
}
