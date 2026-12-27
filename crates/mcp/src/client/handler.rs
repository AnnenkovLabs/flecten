//! What a server may ask of the client and tell it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::BoxFuture;
use fl_proto::mcp::MCP_APP_MIME;
use rmcp::model::{
    ClientCapabilities, ClientConfig, CustomRequest, CustomResult, ElicitRequestParams,
    ElicitResult, ElicitationAction, ElicitationCapability, ErrorData, Implementation,
    ProgressNotificationParam, ProgressToken, ProtocolVersion,
};
use rmcp::service::{NotificationContext, RequestContext};
use rmcp::{ClientHandler, RoleClient};
use serde_json::{Value, json};

use crate::question::{McpElicitationAction, McpElicitationResponse};

/// Runs on every sign of life of a call.
pub(crate) type OnProgress = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ServerList {
    Tools,
    Resources,
    Prompts,
}

/// The owner of a client.
pub(crate) trait ClientEvents: Send + Sync {
    fn list_changed(&self, list: ServerList);

    /// The server asks the person; `params` are those of `elicitation/create`.
    fn elicit(&self, params: Value) -> BoxFuture<'static, McpElicitationResponse>;
}

pub(crate) struct Shared {
    pub info: ClientConfig,
    pub events: Arc<dyn ClientEvents>,
    progress: Mutex<HashMap<ProgressToken, OnProgress>>,
}

impl Shared {
    /// `interactive`: the server may ask the person.
    pub fn new(
        events: Arc<dyn ClientEvents>,
        interactive: bool,
        version: ProtocolVersion,
    ) -> Arc<Self> {
        let mut capabilities = ClientCapabilities::default();
        if interactive {
            let both = ElicitationCapability::new()
                .with_form(Default::default())
                .with_url(Default::default());
            capabilities.elicitation = Some(both);
        }
        if let Value::Object(settings) = json!({"mimeTypes": [MCP_APP_MIME]}) {
            capabilities.extensions =
                Some([("io.modelcontextprotocol/ui".to_owned(), settings)].into());
        }
        let info = ClientConfig::new(capabilities, Implementation::new("flecten", "0.1.0"))
            .with_protocol_version(version);
        Arc::new(Self {
            info,
            events,
            progress: Mutex::default(),
        })
    }

    pub fn progress(&self) -> MutexGuard<'_, HashMap<ProgressToken, OnProgress>> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn elicit(&self, params: Value) -> ElicitResult {
        // A server may ask although the capability was not declared: nobody is there to answer.
        if self.info.capabilities.elicitation.is_none() {
            return ElicitResult::new(ElicitationAction::Decline);
        }
        let answer = self.events.elicit(params).await;
        let result = ElicitResult::new(match answer.action {
            McpElicitationAction::Accept => ElicitationAction::Accept,
            McpElicitationAction::Decline => ElicitationAction::Decline,
            McpElicitationAction::Cancel => ElicitationAction::Cancel,
        });
        match answer.content {
            Some(content) => result.with_content(Value::Object(content)),
            None => result,
        }
    }
}

fn internal(error: serde_json::Error) -> ErrorData {
    ErrorData::internal_error(error.to_string(), None)
}

pub(crate) struct Handler(pub Arc<Shared>);

impl Handler {
    async fn answer(&self, params: Value, context: &RequestContext<RoleClient>) -> ElicitResult {
        tokio::select! {
            answer = self.0.elicit(params) => answer,
            // Dropping the question takes it away from the person.
            () = context.ct.cancelled() => ElicitResult::new(ElicitationAction::Cancel),
        }
    }
}

impl ClientHandler for Handler {
    async fn create_elicitation(
        &self,
        request: ElicitRequestParams,
        context: RequestContext<RoleClient>,
    ) -> Result<ElicitResult, ErrorData> {
        let params = serde_json::to_value(request).map_err(internal)?;
        Ok(self.answer(params, &context).await)
    }

    // No roots are declared, so the request is unknown; the library would answer an empty list.
    #[allow(deprecated)]
    async fn list_roots(
        &self,
        _: RequestContext<RoleClient>,
    ) -> Result<rmcp::model::ListRootsResult, ErrorData> {
        Err(ErrorData::new(
            rmcp::model::ErrorCode::METHOD_NOT_FOUND,
            "roots/list",
            None,
        ))
    }

    async fn on_custom_request(
        &self,
        request: CustomRequest,
        context: RequestContext<RoleClient>,
    ) -> Result<CustomResult, ErrorData> {
        // A form with fields that the library does not know.
        if request.method == "elicitation/create" && self.0.info.capabilities.elicitation.is_some()
        {
            let answer = self
                .answer(request.params.unwrap_or_default(), &context)
                .await;
            return Ok(CustomResult::new(
                serde_json::to_value(answer).map_err(internal)?,
            ));
        }
        Err(ErrorData::new(
            rmcp::model::ErrorCode::METHOD_NOT_FOUND,
            request.method,
            None,
        ))
    }

    async fn on_progress(
        &self,
        params: ProgressNotificationParam,
        _: NotificationContext<RoleClient>,
    ) {
        let call = self.0.progress().get(&params.progress_token).cloned();
        if let Some(call) = call {
            call();
        }
    }

    async fn on_tool_list_changed(&self, _: NotificationContext<RoleClient>) {
        self.0.events.list_changed(ServerList::Tools);
    }

    async fn on_resource_list_changed(&self, _: NotificationContext<RoleClient>) {
        self.0.events.list_changed(ServerList::Resources);
    }

    async fn on_prompt_list_changed(&self, _: NotificationContext<RoleClient>) {
        self.0.events.list_changed(ServerList::Prompts);
    }

    fn get_info(&self) -> ClientConfig {
        self.0.info.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nobody;

    impl ClientEvents for Nobody {
        fn list_changed(&self, _: ServerList) {}

        fn elicit(&self, _: Value) -> BoxFuture<'static, McpElicitationResponse> {
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn a_question_where_nobody_can_answer_is_declined_at_once() {
        let shared = Shared::new(Arc::new(Nobody), false, ProtocolVersion::V_2025_11_25);
        let answer = shared.elicit(json!({"message": "Name?"})).await;
        assert_eq!(answer.action, ElicitationAction::Decline);
    }
}
