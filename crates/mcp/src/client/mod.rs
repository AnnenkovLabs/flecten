//! A connected server: the requests that the product makes, on whatever protocol was agreed.

mod call;
mod error;
mod handler;
mod listen;
mod open;

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{Error, Result, codes};
use rmcp::RoleClient;
use rmcp::model::{
    CallToolRequest, CallToolRequestParams, ClientRequest, GetPromptRequest,
    GetPromptRequestParams, ReadResourceRequest, ReadResourceRequestParams, ServerResult,
};
use rmcp::service::{ClientCacheConfig, Peer, RunningService, ServiceError};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub(crate) use handler::{ClientEvents, OnProgress, ServerList};
pub(crate) use open::{Opening, open};

use crate::catalog::{McpPrompt, McpResource, McpResourceTemplate};
use crate::definition::{McpServerInfo, McpToolDefinition};
use crate::problem::Failure;
use crate::visible::{strip_hidden, visible};
use handler::{Handler, Shared};

const MAX_PAGES: usize = 100;
/// A process gets time to end by itself before it is killed.
const CLOSE_WAIT: Duration = Duration::from_secs(10);

/// One open connection. Dropping it closes it in the background.
pub(crate) struct Client {
    peer: Peer<RoleClient>,
    shared: Arc<Shared>,
    timeout: Duration,
    stop: CancellationToken,
    ended: watch::Receiver<()>,
}

/// A protocol value as a type of this crate.
fn read<T: DeserializeOwned>(method: &str, value: impl Serialize) -> Result<T> {
    let invalid = |error: serde_json::Error| {
        Failure::NotMcp.error(format!("MCP {method} returned invalid data: {error}"))
    };
    let value = strip_hidden(serde_json::to_value(value).map_err(invalid)?);
    fl_base::json::from_value(value).map_err(invalid)
}

impl Client {
    /// Takes over a connection that is ready; `timeout` limits each request except tool calls.
    async fn new(
        service: RunningService<RoleClient, Handler>,
        shared: Arc<Shared>,
        timeout: Duration,
        stop: CancellationToken,
    ) -> Self {
        let peer = service.peer().clone();
        // The lists are kept by the connection, which also knows when they change.
        peer.set_response_cache_config(ClientCacheConfig::disabled())
            .await;
        let (end, ended) = watch::channel(());
        let listening = listen::listen(peer.clone(), shared.events.clone());
        fl_base::task::spawn(
            "mcp-client",
            Box::pin(async move {
                let _end = end;
                tokio::select! {
                    _ = service.waiting() => {}
                    // The end of the subscription is not the end of the connection.
                    () = async { listening.await; std::future::pending().await } => {}
                }
            }),
        );
        Self {
            peer,
            shared,
            timeout,
            stop,
            ended,
        }
    }

    async fn limited<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        let late = |_| Error::new(codes::TIMEOUT, "Request timed out");
        // The futures of the library are large: boxed, they do not fill the stack of a thread.
        tokio::time::timeout(self.timeout, Box::pin(work))
            .await
            .map_err(late)?
    }

    async fn list<I: Serialize, T: DeserializeOwned>(
        &self,
        method: &str,
        pages: impl Future<Output = Result<I, ServiceError>>,
    ) -> Result<Vec<T>> {
        read(
            method,
            self.limited(async { pages.await.map_err(error::request) })
                .await?,
        )
    }

    pub async fn list_tools(&self) -> Result<Vec<McpToolDefinition>> {
        if self
            .peer
            .peer_info()
            .is_some_and(|info| info.capabilities.tools.is_none())
        {
            return Ok(Vec::new());
        }
        let pages = async {
            let pages = self.peer.list_all_tools_with_max_pages(MAX_PAGES);
            Ok(Box::pin(pages).await?.items)
        };
        self.list("tools/list", pages).await
    }

    pub async fn list_resources(&self) -> Result<Vec<McpResource>> {
        let pages = async {
            let pages = self.peer.list_all_resources_with_max_pages(MAX_PAGES);
            Ok(Box::pin(pages).await?.items)
        };
        self.list("resources/list", pages).await
    }

    pub async fn list_templates(&self) -> Result<Vec<McpResourceTemplate>> {
        let pages = async {
            let pages = self
                .peer
                .list_all_resource_templates_with_max_pages(MAX_PAGES);
            Ok(Box::pin(pages).await?.items)
        };
        self.list("resources/templates/list", pages).await
    }

    pub async fn list_prompts(&self) -> Result<Vec<McpPrompt>> {
        let pages = async {
            let pages = self.peer.list_all_prompts_with_max_pages(MAX_PAGES);
            Ok(Box::pin(pages).await?.items)
        };
        self.list("prompts/list", pages).await
    }

    /// The whole `resources/read` result.
    pub async fn read_resource(&self, uri: &str) -> Result<JsonObject> {
        let make = |round: call::Round| {
            let mut params = ReadResourceRequestParams::new(uri);
            params.input_responses = round.responses;
            params.request_state = round.state;
            ClientRequest::ReadResourceRequest(ReadResourceRequest::new(params))
        };
        let result = self
            .limited(call::drive(&self.peer, &self.shared, make, None))
            .await?;
        object("resources/read", result, "contents")
    }

    /// The whole `prompts/get` result.
    pub async fn get_prompt(
        &self,
        name: &str,
        arguments: Option<JsonObject>,
    ) -> Result<JsonObject> {
        let make = |round: call::Round| {
            let mut params = GetPromptRequestParams::new(name);
            params.arguments = arguments.clone();
            params.input_responses = round.responses;
            params.request_state = round.state;
            ClientRequest::GetPromptRequest(GetPromptRequest::new(params))
        };
        let result = self
            .limited(call::drive(&self.peer, &self.shared, make, None))
            .await?;
        object("prompts/get", result, "messages")
    }

    /// The whole `tools/call` result. The caller sets the time limit by dropping the future, which
    /// also takes the call back.
    pub async fn call_tool(
        &self,
        name: &str,
        arguments: JsonObject,
        meta: Option<JsonObject>,
        on_progress: Option<OnProgress>,
    ) -> Result<JsonObject> {
        let make = |round: call::Round| {
            let mut params =
                CallToolRequestParams::new(name.to_owned()).with_arguments(arguments.clone());
            params.meta = meta.clone().map(Into::into);
            params.input_responses = round.responses;
            params.request_state = round.state;
            ClientRequest::CallToolRequest(CallToolRequest::new(params))
        };
        match call::drive(&self.peer, &self.shared, make, on_progress).await? {
            // A call without anything to say may answer with an empty object.
            ServerResult::EmptyResult(_) => Ok(JsonObject::new()),
            result => match serde_json::to_value(result)? {
                Value::Object(result) => Ok(result),
                _ => Err(Failure::NotMcp.error("MCP tools/call returned invalid data")),
            },
        }
    }

    pub fn protocol(&self) -> Option<String> {
        Some(self.peer.peer_info()?.protocol_version.as_str().to_owned())
    }

    /// What the server says about itself.
    pub fn server(&self) -> Option<McpServerInfo> {
        let info = self.peer.peer_info()?;
        read("initialize", info.server_info.as_ref()?).ok()
    }

    pub fn instructions(&self) -> Option<String> {
        let text = self.peer.peer_info()?.instructions.clone()?;
        Some(visible(text))
    }

    pub fn has_resources(&self) -> bool {
        self.peer
            .peer_info()
            .is_some_and(|info| info.capabilities.resources.is_some())
    }

    pub fn has_prompts(&self) -> bool {
        self.peer
            .peer_info()
            .is_some_and(|info| info.capabilities.prompts.is_some())
    }

    /// Resolves when the connection has ended, for whatever reason.
    pub fn ended(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut ended = self.ended.clone();
        async move { while ended.changed().await.is_ok() {} }
    }

    pub fn close(&self) -> impl Future<Output = ()> + Send + 'static {
        self.stop.cancel();
        let ended = self.ended();
        async move {
            let _ = tokio::time::timeout(CLOSE_WAIT, ended).await;
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

fn object(method: &str, result: ServerResult, key: &str) -> Result<JsonObject> {
    match serde_json::to_value(result)? {
        Value::Object(result) if result.get(key).is_some_and(Value::is_array) => Ok(result),
        _ => Err(Failure::NotMcp.error(format!("MCP {method} returned invalid data: no {key}"))),
    }
}
