//! Requests to a remote server: its headers, its sign-in and its origin.

use std::sync::Arc;

use bytes::Bytes;
use fl_base::{Error, Result};
use fl_config::McpHttpServerConfig;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, WWW_AUTHENTICATE};
use reqwest::{Method, Response, StatusCode};
use rmcp::transport::auth::WWWAuthenticateParams;
use url::Url;

use crate::oauth::{McpChallenge, TokenProvider};
use crate::problem::{Failure, MCP_FAILED};
use crate::web;

/// Text for the log of the server.
pub(crate) type Report = Arc<dyn Fn(&str) + Send + Sync>;

/// The address of a server with everything a request to it carries. Cloning is cheap.
#[derive(Clone)]
pub(crate) struct HttpServer(Arc<Inner>);

struct Inner {
    client: reqwest::Client,
    url: Url,
    headers: HeaderMap,
    provider: Option<Arc<dyn TokenProvider>>,
    report: Report,
}

impl HttpServer {
    pub fn new(
        config: &McpHttpServerConfig,
        provider: Option<Arc<dyn TokenProvider>>,
        report: Report,
    ) -> Result<Self> {
        let url = Url::parse(&config.url).map_err(|error| Error::invalid(error.to_string()))?;
        let mut headers = HeaderMap::new();
        web::add_headers(&mut headers, config.headers.iter())?;
        let client = web::origin_client()?;
        Ok(Self(Arc::new(Inner {
            client,
            url,
            headers,
            provider,
            report,
        })))
    }

    pub fn url(&self) -> &Url {
        &self.0.url
    }

    pub fn report(&self, text: &str) {
        (self.0.report)(text);
    }

    /// Sends a request with the saved token. A refused token is renewed once; a sign-in is never
    /// started here. Any other answer is given back as it is.
    pub async fn send(
        &self,
        method: Method,
        url: &Url,
        headers: &HeaderMap,
        body: Option<Bytes>,
    ) -> Result<Response> {
        let response = self.attempt(&method, url, headers, body.clone()).await?;
        let Some(provider) = &self.0.provider else {
            return Ok(response);
        };
        if response.status() != StatusCode::UNAUTHORIZED {
            return Ok(response);
        }
        let asked = self.challenge(&response).unwrap_or_default();
        provider.challenge(McpChallenge {
            scope: asked.scope,
            resource_metadata: asked.resource_metadata_url,
        });
        if provider.refresh().await?.is_none() {
            return Err(Failure::Unauthorized.error("Unauthorized"));
        }
        let response = self.attempt(&method, url, headers, body).await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            let text = "Server returned 401 after re-authentication";
            return Err(Error::new(MCP_FAILED, text).with_status(401));
        }
        Ok(response)
    }

    /// Sends a request with the saved token and gives back the answer, whatever it is.
    pub async fn attempt(
        &self,
        method: &Method,
        url: &Url,
        given: &HeaderMap,
        body: Option<Bytes>,
    ) -> Result<Response> {
        let mut headers = HeaderMap::new();
        if let Some(provider) = &self.0.provider
            && let Some(token) = provider.token().await?
        {
            let mut value = HeaderValue::try_from(format!("Bearer {token}"))
                .map_err(|_| Error::invalid("The saved token is not valid"))?;
            value.set_sensitive(true);
            headers.insert(AUTHORIZATION, value);
        }
        // The settings win over the token, and the protocol over the settings.
        headers.extend(self.0.headers.clone());
        headers.extend(given.clone());
        let mut request = self
            .0
            .client
            .request(method.clone(), url.clone())
            .headers(headers);
        if let Some(body) = body {
            request = request.body(body);
        }
        web::within_origin(&self.0.client, request.build().map_err(web::network_error)?).await
    }

    fn challenge(&self, response: &Response) -> Option<WWWAuthenticateParams> {
        let header = response.headers().get(WWW_AUTHENTICATE)?.to_str().ok()?;
        Some(WWWAuthenticateParams::parse(header, &self.0.url))
    }

    /// Set when the sign-in is good but does not cover the request.
    pub fn insufficient_scope(&self, response: &Response) -> Option<Error> {
        let asked = self
            .challenge(response)
            .filter(|_| response.status() == StatusCode::FORBIDDEN)?;
        if !asked.is_insufficient_scope() {
            return None;
        }
        let text = match &asked.scope {
            Some(scope) => format!("Insufficient scope: required \"{scope}\""),
            None => "Insufficient scope".to_owned(),
        };
        Some(Failure::InsufficientScope(asked.scope).error(text))
    }
}
