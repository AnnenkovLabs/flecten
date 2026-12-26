//! Requests to a sign-in service.

use std::time::Duration;

use bytes::Bytes;
use fl_base::{Error, Result};
use fl_config::McpHttpServerConfig;
use reqwest::header::{ACCEPT, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, Response};
use serde::de::DeserializeOwned;
use url::Url;

use crate::problem::MCP_FAILED;
use crate::web;

const MAX_BODY: usize = 1024 * 1024;
const PROTOCOL_VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");

/// Requests to the sign-in service. The headers of the settings go only to the server itself.
pub(super) struct Http {
    client: reqwest::Client,
    pub server: Url,
    headers: HeaderMap,
    timeout: Duration,
}

pub(super) fn failed(text: impl Into<String>) -> Error {
    Error::new(MCP_FAILED, text)
}

pub(super) fn parse_url(address: &str) -> Result<Url> {
    Url::parse(address).map_err(|error| failed(format!("Invalid address {address}: {error}")))
}

impl Http {
    pub fn new(config: &McpHttpServerConfig) -> Result<Self> {
        let mut headers = HeaderMap::new();
        web::add_headers(&mut headers, config.headers.iter())?;
        Ok(Self {
            client: web::origin_client()?,
            server: parse_url(&config.url)?,
            headers,
            timeout: Duration::from_millis(config.timeout_ms),
        })
    }

    pub async fn send(
        &self,
        method: Method,
        url: &Url,
        given: HeaderMap,
        body: Option<Bytes>,
    ) -> Result<Response> {
        let mut headers = HeaderMap::new();
        if url.origin() == self.server.origin() {
            headers.extend(self.headers.clone());
        }
        headers.extend(given);
        let mut request = self
            .client
            .request(method, url.clone())
            .headers(headers)
            .timeout(self.timeout);
        if let Some(body) = body {
            request = request.body(body);
        }
        web::follow(
            &self.client,
            request.build().map_err(web::network_error)?,
            true,
        )
        .await
    }

    pub async fn get(&self, url: &Url) -> Result<Response> {
        let mut headers = HeaderMap::new();
        headers.insert(PROTOCOL_VERSION, HeaderValue::from_static("2025-11-25"));
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        self.send(Method::GET, url, headers, None).await
    }
}

/// The JSON body of an answer.
pub(super) async fn body<T: DeserializeOwned>(response: Response) -> Result<T> {
    let bytes = web::read_all(response, MAX_BODY).await?;
    fl_base::json::from_slice(&bytes)
        .map_err(|error| failed(format!("Invalid OAuth answer: {error}")))
}
