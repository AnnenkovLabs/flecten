//! Asks a model what it can do with a few short requests.

use std::time::{Duration, Instant};

use fl_base::{Abort, BoxFuture, Error};
use fl_config::{ModelConfig, ProviderConfig};
use fl_events::Message;
use fl_events::provider::{ModelEvent, ModelRequest, ToolChoice, ToolSchema};
use fl_proto::reasoning_effort::ReasoningEffort;
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::json;

use crate::provider_test::{check_config, output_limit};
use crate::registry::ProviderRegistry;

/// What a probe found.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub text: bool,
    pub tools: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(25);

fn read_tool() -> ToolSchema {
    let parameters = json!({
        "type": "object",
        "properties": { "path": { "type": "string", "description": "File path to read" } },
        "required": ["path"],
        "additionalProperties": false,
    });
    ToolSchema {
        name: "read".to_owned(),
        description: "Read a file from the workspace.".to_owned(),
        parameters: parameters.as_object().cloned().unwrap_or_default().into(),
        defer_loading: None,
    }
}

#[derive(Default)]
struct Answer {
    text: String,
    has_reasoning: bool,
    has_read_call: bool,
    has_call: bool,
    error: Option<String>,
}

impl ProviderRegistry {
    async fn collect(
        &self,
        id: &str,
        definition: &ProviderConfig,
        request: ModelRequest,
    ) -> Answer {
        let mut answer = Answer::default();
        let config = check_config(id, definition.clone(), &request.model, request.max_tokens);
        let active = match self.create_provider(&config, Some(id)) {
            Ok(active) => active,
            Err(error) => {
                answer.error = Some(error.message);
                return answer;
            }
        };
        let reason = Error::new(fl_base::error::codes::TIMEOUT, "probe timed out");
        let signal = Abort::new().with_timeout_reason(PROBE_TIMEOUT, reason);
        let mut events = active.provider.stream(request, signal, None);
        while let Some(event) = events.next().await {
            match event {
                Ok(ModelEvent::Text { delta }) => answer.text.push_str(&delta),
                Ok(ModelEvent::Reasoning { .. }) => answer.has_reasoning = true,
                Ok(ModelEvent::ToolCall { name, .. }) => {
                    answer.has_call = true;
                    answer.has_read_call |= name == "read";
                }
                Ok(ModelEvent::Done { .. }) => break,
                Ok(_) => {}
                Err(error) => {
                    answer.error = Some(error.message);
                    break;
                }
            }
        }
        answer
    }

    /// Whether the model answers, calls tools and shows reasoning. `provider_id` is the entry
    /// the settings keep it under, whose reported limits the probe shares.
    pub fn probe_model(
        &self,
        provider_id: &str,
        definition: &ProviderConfig,
        model_id: &str,
    ) -> BoxFuture<'static, ProbeResult> {
        let registry = self.clone();
        let id = provider_id.to_owned();
        let model = model_id.to_owned();
        let mut definition = definition.clone();
        let entry = definition.models.entry(model.clone()).or_default();
        *entry = ModelConfig {
            name: entry.name.clone().or_else(|| Some(model.clone())),
            tools: Some(true),
            reasoning: Some(true),
            ..entry.clone()
        };
        let mut transport = definition.transport.take().unwrap_or_default();
        transport.retries = Some(0);
        definition.transport = Some(transport);
        Box::pin(async move {
            let started = Instant::now();
            let tokens = output_limit(&definition, &model);
            let ask = |prompt: &str| ModelRequest {
                model: model.clone(),
                system: "You are a capability probe. Follow the instruction exactly.".to_owned(),
                max_tokens: tokens,
                messages: vec![Message::user(prompt.to_owned())].into(),
                ..ModelRequest::default()
            };
            let text = registry
                .collect(&id, &definition, ask("Reply with the single word OK."))
                .await;
            let prompt = "Use the read tool to read package.json. Do not answer with text.";
            let request = ModelRequest {
                tools: vec![read_tool()].into(),
                tool_choice: Some(ToolChoice::Required),
                ..ask(prompt)
            };
            let mut tools = registry.collect(&id, &definition, request).await;
            if !tools.has_call {
                let prompt =
                    "Call the read tool with path package.json. This is a capability test.";
                let request = ModelRequest {
                    tools: vec![read_tool()].into(),
                    tool_choice: Some(ToolChoice::Auto),
                    ..ask(prompt)
                };
                tools = registry.collect(&id, &definition, request).await;
            }
            let request = ModelRequest {
                reasoning: Some(ReasoningEffort::High),
                ..ask("Think through 17 * 23 step by step, then reply with the number.")
            };
            let reasoning = registry.collect(&id, &definition, request).await;
            ProbeResult {
                text: !fl_base::strings::trim(&text.text).is_empty() && text.error.is_none(),
                tools: tools.has_read_call,
                reasoning: reasoning.has_reasoning.then_some(true),
                latency_ms: started.elapsed().as_millis() as u64,
                error: text.error,
            }
        })
    }
}
