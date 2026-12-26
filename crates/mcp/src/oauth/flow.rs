//! The steps from the wish to sign in to the page of the service.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::hash::{random_bytes, sha256};
use fl_base::{Result, task};
use tokio_util::sync::CancellationToken;
use url::Url;

use super::callback::listen;
use super::client::McpOAuthClient;
use super::discovery::discover;
use super::grant::{Registration, register, registration_error};
use super::http::{Http, failed, parse_url};
use super::saved::configured;
use super::service::Service;
use crate::web;

const TIME_LIMIT: Duration = Duration::from_secs(300);

/// A sign-in that waits for the browser.
pub(super) struct Flow {
    pub state: String,
    pub verifier: String,
    pub redirect: String,
    pub service: Service,
    pub client: Registration,
    pub resource: Option<String>,
}

fn secret() -> String {
    URL_SAFE_NO_PAD.encode(random_bytes::<32>())
}

/// Every scope of `scopes` once, or nothing.
pub(super) fn scope_union(scopes: &[Option<String>]) -> Option<String> {
    let mut union: Vec<&str> = Vec::new();
    for scope in scopes
        .iter()
        .flatten()
        .flat_map(|scope| scope.split_whitespace())
    {
        if !union.contains(&scope) {
            union.push(scope);
        }
    }
    (!union.is_empty()).then(|| union.join(" "))
}

impl McpOAuthClient {
    /// Finds the service, registers when it does not know Flecten yet, and gives the page to open.
    pub(super) async fn prepare(
        &self,
        attempt: u64,
        stop: CancellationToken,
    ) -> Result<(String, Flow)> {
        let client = self.clone();
        let on_return =
            Arc::new(move |parameters| Box::pin(client.clone().returned(parameters)) as _);
        let (redirect, port) = listen(on_return, stop.clone()).await?;
        self.lock().port = Some(port);
        let client = self.clone();
        task::spawn(
            "mcp-sign-in-limit",
            Box::pin(async move {
                tokio::select! {
                    () = stop.cancelled() => {}
                    () = tokio::time::sleep(TIME_LIMIT) => client.expire(attempt),
                }
            }),
        );

        let config = &self.0.config;
        let http = Http::new(config)?;
        let described = self.lock().challenge.resource_metadata.clone();
        let service = discover(&http, described.as_ref()).await?;
        let resource = service
            .resource(&parse_url(&config.url)?)?
            .map(str::to_owned);
        let scope = service.scope(self.wanted_scope().await?);
        let issuer = service.issuer();
        let known = match configured(config) {
            Some(client) => Some(client),
            None => self
                .0
                .saved
                .registration(issuer)
                .await?
                .filter(|known| !known.is_for_another(&redirect)),
        };
        let client = match known {
            Some(client) => client,
            None => {
                let registered = register(&http, &service, &redirect, scope.as_deref()).await;
                let client = registered.map_err(registration_error)?;
                self.0.saved.save_registration(&client, issuer).await?;
                client
            }
        };
        let flow = Flow {
            state: secret(),
            verifier: secret(),
            redirect,
            service,
            client,
            resource,
        };
        Ok((flow.page(scope.as_deref())?, flow))
    }
}

impl Flow {
    fn page(&self, scope: Option<&str>) -> Result<String> {
        let mut url = self
            .service
            .endpoint(|metadata| &metadata.authorization_endpoint, "/authorize");
        if let Some(metadata) = &self.service.metadata {
            if !metadata
                .response_types_supported
                .iter()
                .any(|kind| kind == "code")
            {
                return Err(failed(
                    "Incompatible auth server: does not support response type code",
                ));
            }
            let methods = &metadata.code_challenge_methods_supported;
            if methods
                .as_ref()
                .is_some_and(|methods| !methods.iter().any(|method| method == "S256"))
            {
                return Err(failed(
                    "Incompatible auth server: does not support code challenge method S256",
                ));
            }
        }
        if !web::is_private(&url) {
            return Err(failed("OAuth authorization URL must use HTTPS"));
        }
        let challenge = URL_SAFE_NO_PAD.encode(sha256(self.verifier.as_bytes()));
        let consent =
            scope.is_some_and(|scope| scope.split(' ').any(|part| part == "offline_access"));
        let added = [
            ("response_type", Some("code")),
            ("client_id", Some(self.client.client_id.as_str())),
            ("code_challenge", Some(challenge.as_str())),
            ("code_challenge_method", Some("S256")),
            ("redirect_uri", Some(self.redirect.as_str())),
            ("state", Some(self.state.as_str())),
            ("scope", scope),
            ("prompt", consent.then_some("consent")),
            ("resource", self.resource.as_deref()),
        ];
        let added = added
            .into_iter()
            .filter_map(|(name, value)| Some((name, value?)));
        let own: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let own = own
            .iter()
            .filter(|(name, _)| !added.clone().any(|(taken, _)| taken == name));
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(own)
            .extend_pairs(added)
            .finish();
        url.set_query(Some(&query));
        Ok(Url::into(url))
    }

    /// An answer of another service must not be used with this one, by RFC 9207.
    pub(super) fn check_issuer(&self, named: Option<&str>) -> Result<()> {
        let Some(metadata) = &self.service.metadata else {
            return Ok(());
        };
        let expected = metadata.issuer.as_str();
        let matches = named.map_or(
            !metadata.authorization_response_iss_parameter_supported,
            |named| named == expected,
        );
        if matches {
            return Ok(());
        }
        let named = named.map_or("nothing".to_owned(), |named| format!("{named:?}"));
        Err(failed(format!(
            "Issuer mismatch in authorization response (RFC 9207): expected {expected:?}, received {named}"
        )))
    }
}
