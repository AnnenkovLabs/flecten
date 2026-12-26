//! The five steps of the harness that a module may replace or wrap.
//!
//! A module runs in another process, so what it gets and gives is JSON; the types below are that
//! JSON. What cannot cross stays in `ServiceLive`, for the built-in step and for calls back.

use std::collections::BTreeMap;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::event::RunRole;
use fl_events::provider::{ModelRequest, ToolSchema};
use fl_events::{ImagePart, Message};
use fl_proto::modules::{ModuleServiceMode, ModuleServiceView};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::str_enum;
use futures_util::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{EventSink, ModelProvider, OnDrop, ToolContext};

str_enum!(
    /// The built-in services by contract id. A module can add others under ids of its own.
    HarnessService {
        /// `StorageRequest` in, the value of the operation out.
        Storage = "harness.storage@1",
        /// `AgentServiceInput` in, `LoopResult` out.
        Agent = "harness.agent@1",
        /// `ModelServiceInput` in, a stream of `ModelEvent` out.
        Model = "harness.model@1",
        /// `CompactServiceInput` in, `CompactServiceOutput` out.
        Compact = "harness.compact@1",
        /// `ToolServiceInput` in, `ToolResult` out.
        Tool = "harness.tool@1",
    }
);

/// One run of the agent loop. The loop keeps `system` and `tools` as they were: a call that comes
/// back with others is an error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentServiceInput {
    pub prompt: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RunRole>,
    pub system: String,
    pub tools: Vec<ToolSchema>,
    /// The conversation before the prompt.
    pub messages: Vec<Message>,
    pub max_turns: u32,
    /// Pictures of the prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<ImagePart>>,
    /// The rest is for a module that sends the requests to the model itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

/// One request to a model. System, tools and messages have to stay as they were.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelServiceInput {
    pub request: ModelRequest,
    /// Id of the provider in the settings.
    pub provider: String,
}

/// One compaction of a conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactServiceInput {
    pub messages: Vec<Message>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RunRole>,
    pub system: String,
    pub tools: Vec<ToolSchema>,
    pub context_window: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_set_tokens: Option<u64>,
    pub reserve_tokens: u64,
}

/// What a compaction did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactServiceOutput {
    pub compacted: bool,
    /// Estimated size of the next request.
    pub used: u64,
    /// Why nothing changed: `nothing_to_compact`, `no_reduction` and other codes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The conversation to go on with.
    pub messages: Vec<Message>,
}

/// One authorized tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolServiceInput {
    pub tool: String,
    pub input: Value,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    pub cwd: String,
}

/// The part of a call that stays in this process.
#[derive(Clone, Default)]
pub struct ServiceLive {
    /// Set for `Tool`, `Agent` and `Compact`.
    pub context: Option<ToolContext>,
    /// Set for `Model`, `Agent` and `Compact`.
    pub provider: Option<Arc<dyn ModelProvider>>,
    pub emit: Option<EventSink>,
    /// Fires when an agent run should finish its step and stop.
    pub stop: Option<Abort>,
    /// The services as this call sees them: calls through it keep the modules of the outer call,
    /// even when they are reloaded meanwhile. Set by `Services::invoke`.
    pub services: Option<Arc<dyn Services>>,
}

/// A call to a service.
#[derive(Clone)]
pub struct ServiceCall {
    /// Contract id, `HarnessService::as_str` for the built-in ones.
    pub service: String,
    pub input: Value,
    pub signal: Abort,
    pub live: ServiceLive,
}

impl ServiceCall {
    /// A call to a built-in service.
    pub fn new(service: HarnessService, input: Value, signal: Abort, live: ServiceLive) -> Self {
        Self {
            service: service.as_str().into(),
            input,
            signal,
            live,
        }
    }
}

/// What a service answers.
pub enum ServiceReply {
    Value(Value),
    /// The modules of the call stay loaded until the stream ends or is dropped.
    Stream(BoxStream<'static, Result<Value>>),
}

impl ServiceReply {
    /// The value of a service that does not stream.
    pub fn into_value(self) -> Result<Value> {
        match self {
            Self::Value(value) => Ok(value),
            Self::Stream(_) => Err(Error::internal("The service answered with a stream.")),
        }
    }
}

/// The step a layer builds on: the built-in one or that of the layer below.
pub type ServiceNext =
    Arc<dyn Fn(ServiceCall) -> BoxFuture<'static, Result<ServiceReply>> + Send + Sync>;

/// A service of a module.
pub trait ServiceHandler: Send + Sync {
    /// Answers a call. `next` is set for a wrapper; what it answers may be changed on the way.
    fn call(
        &self,
        call: ServiceCall,
        next: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>>;
}

/// One service a module offers.
#[derive(Clone)]
pub struct ServiceRegistration {
    pub id: String,
    /// The id for a built-in contract, otherwise the JSON schemas of input and output. Two sides
    /// fit when it is the same.
    pub signature: String,
    pub mode: ModuleServiceMode,
    pub handler: Arc<dyn ServiceHandler>,
}

/// The services of one loaded module.
pub trait ServiceLayer: Send + Sync {
    /// Name of the module.
    fn owner(&self) -> &str;

    fn registrations(&self) -> Vec<ServiceRegistration>;

    /// Services the module needs from others: signature by id.
    fn requirements(&self) -> BTreeMap<String, String>;

    /// Keeps the module loaded until the handle is dropped. Fails for an unloaded module, unless
    /// `pinned` (a call inside a running one) and something still uses it.
    fn acquire(&self, pinned: bool) -> Result<OnDrop>;
}

/// The services of a session with every loaded module applied in order.
pub trait Services: Send + Sync {
    /// Whether a module offers or changes the service. Without one the caller runs its own step
    /// directly and saves the conversion to JSON.
    fn has(&self, id: &str) -> bool;

    /// The signature of a service as `invoke` would call it, for a caller that has to fit it.
    fn signature(&self, _id: &str) -> Option<String> {
        None
    }

    fn inspect(&self) -> Vec<ModuleServiceView>;

    /// Checks that the layers fit together; `defaults` are the built-in services by id.
    fn validate(&self, defaults: &[HarnessService]) -> Result<()>;

    /// Calls a service through all layers; `fallback` is the built-in step. A reload changes the
    /// next call, never a running one.
    fn invoke(
        &self,
        call: ServiceCall,
        fallback: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>>;
}

/// Reads the layers loaded now.
pub type ServiceLayers = Arc<dyn Fn() -> Vec<Arc<dyn ServiceLayer>> + Send + Sync>;

/// Puts layers together. `fl-hooks` has the implementation and the app gives it to `fl-modules`.
pub type ServicesFactory = Arc<dyn Fn(ServiceLayers) -> Arc<dyn Services> + Send + Sync>;
