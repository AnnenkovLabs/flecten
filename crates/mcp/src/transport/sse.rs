//! Servers from before Streamable HTTP: one stream brings messages, and messages to the server are
//! posted to the address that the stream names first.

use bytes::Bytes;
use fl_base::{Error, Result, task};
use futures_util::{Stream, StreamExt};
use reqwest::Method;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use rmcp::RoleClient;
use rmcp::model::{ClientJsonRpcMessage, JsonRpcMessage, ServerJsonRpcMessage, ServerResult};
use rmcp::transport::Transport;
use sse_stream::{Error as SseError, Sse, SseStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use url::Url;

use super::http::HttpServer;
use crate::problem::{Failure, MCP_FAILED};
use crate::web;

const PROTOCOL_VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");
const MAX_ERROR: usize = 64 * 1024;

pub(crate) struct SseTransport {
    server: HttpServer,
    endpoint: Url,
    /// The version that `initialize` agreed on, which later messages name.
    version: Option<HeaderValue>,
    messages: mpsc::Receiver<ServerJsonRpcMessage>,
    reader: JoinHandle<()>,
}

impl SseTransport {
    /// Opens the stream and waits for the address of the messages.
    pub async fn open(server: HttpServer) -> Result<Self> {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
        let response = server
            .send(Method::GET, server.url(), &headers, None)
            .await?;
        let status = response.status();
        if !status.is_success() {
            let text = format!("SSE error: Non-200 status code ({})", status.as_u16());
            return Err(Error::new(MCP_FAILED, text).with_status(status.as_u16()));
        }
        if web::media_type(response.headers()).as_deref() != Some("text/event-stream") {
            return Err(Failure::NotMcp.error("SSE error: Invalid content type"));
        }
        let mut events = SseStream::from_bytes_stream(response.bytes_stream()).boxed();
        let endpoint = endpoint(server.url(), &mut events).await?;
        let (send, messages) = mpsc::channel(64);
        let log = server.clone();
        let reader = task::spawn(
            "mcp-sse",
            Box::pin(async move {
                while let Some(event) = events.next().await {
                    let data = match event {
                        // An event without a name is a message too.
                        Ok(event) if event.event.as_deref().unwrap_or("message") == "message" => {
                            event.data.unwrap_or_default()
                        }
                        Ok(_) => continue,
                        Err(error) => {
                            return log.report(&format!("SSE stream disconnected: {error}"));
                        }
                    };
                    match fl_base::json::from_str(&data) {
                        Ok(message) => {
                            if send.send(message).await.is_err() {
                                return;
                            }
                        }
                        Err(error) => log.report(&format!("Invalid MCP message: {error}")),
                    }
                }
            }),
        );
        Ok(Self {
            server,
            endpoint,
            version: None,
            messages,
            reader,
        })
    }
}

/// Reads the stream up to its first event, which names the address.
async fn endpoint(
    base: &Url,
    events: &mut (impl Stream<Item = Result<Sse, SseError>> + Unpin),
) -> Result<Url> {
    while let Some(event) = events.next().await {
        let event = event.map_err(|error| Failure::Closed.error(format!("SSE error: {error}")))?;
        if event.event.as_deref() != Some("endpoint") {
            continue;
        }
        let url = base
            .join(event.data.as_deref().unwrap_or_default())
            .map_err(|error| Failure::NotMcp.error(format!("Invalid endpoint: {error}")))?;
        if url.origin() != base.origin() {
            let origin = url.origin().ascii_serialization();
            let text = format!("Endpoint origin does not match connection origin: {origin}");
            return Err(Error::new(MCP_FAILED, text));
        }
        return Ok(url);
    }
    Err(Failure::Closed.error("SSE stream closed before it named an endpoint"))
}

async fn post(
    server: HttpServer,
    endpoint: Url,
    version: Option<HeaderValue>,
    body: Bytes,
) -> Result<()> {
    let mut headers = HeaderMap::new();
    headers.extend(version.map(|version| (PROTOCOL_VERSION, version)));
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let response = server
        .send(Method::POST, &endpoint, &headers, Some(body))
        .await?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    if let Some(error) = server.insufficient_scope(&response) {
        return Err(error);
    }
    let text = web::read_start(response, MAX_ERROR).await;
    let text = format!(
        "Error POSTing to endpoint (HTTP {}): {text}",
        status.as_u16()
    );
    Err(Error::new(MCP_FAILED, text).with_status(status.as_u16()))
}

impl Transport<RoleClient> for SseTransport {
    type Error = Error;

    fn send(
        &mut self,
        item: ClientJsonRpcMessage,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let (server, endpoint) = (self.server.clone(), self.endpoint.clone());
        let version = self.version.clone();
        async move { post(server, endpoint, version, serde_json::to_vec(&item)?.into()).await }
    }

    async fn receive(&mut self) -> Option<ServerJsonRpcMessage> {
        let message = self.messages.recv().await?;
        if let JsonRpcMessage::Response(response) = &message
            && let ServerResult::InitializeResult(agreed) = &response.result
        {
            self.version = HeaderValue::from_str(agreed.protocol_version.as_str()).ok();
        }
        Some(message)
    }

    async fn close(&mut self) -> Result<()> {
        self.reader.abort();
        Ok(())
    }
}

impl Drop for SseTransport {
    fn drop(&mut self) {
        self.reader.abort();
    }
}
