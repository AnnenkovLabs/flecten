//! A registry for tests.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};

use fl_base::{BoxFuture, Result};
use fl_events::provider::ToolSchema;
use fl_events::{Message, ToolCall, ToolResult};
use fl_ports::testing::FakeTool;
use fl_ports::{
    AuthorizeTool, PreparedCall, ReshapeTool, Tool, ToolContext, ToolLimits, ToolLoading,
    ToolRegistry,
};
use serde_json::Value;

/// Tools without repair, logs or loading. Arguments with `"broken": true` are refused, as are
/// calls of the tools in `waiting`. An argument `typo` is dropped, which counts as a repair.
pub struct Registry {
    tools: Vec<Arc<dyn Tool>>,
    authorize: Option<AuthorizeTool>,
    pub waiting: HashSet<String>,
    pub refused: Mutex<Vec<String>>,
}

impl Registry {
    pub fn new(tools: Vec<FakeTool>) -> Self {
        let tools = tools
            .into_iter()
            .map(|tool| Arc::new(tool) as Arc<dyn Tool>);
        Self::of(tools.collect(), None)
    }

    pub fn of(tools: Vec<Arc<dyn Tool>>, authorize: Option<AuthorizeTool>) -> Self {
        Self {
            tools,
            authorize,
            waiting: HashSet::new(),
            refused: Mutex::default(),
        }
    }
}

impl ToolRegistry for Registry {
    fn for_session(self: Arc<Self>, _messages: &[Message]) -> Arc<dyn ToolRegistry> {
        self
    }

    fn for_model(self: Arc<Self>, _waits_up_to: ToolLoading) -> Arc<dyn ToolRegistry> {
        self
    }

    fn keep_texts(self: Arc<Self>, _texts: &BTreeMap<String, String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn hide_specs(self: Arc<Self>, _names: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn reshape(self: Arc<Self>, _transform: ReshapeTool<'_>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn without(self: Arc<Self>, _names: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        self
    }

    fn set_limits(&self, _limits: ToolLimits) {}

    fn waits(&self, name: &str) -> bool {
        self.waiting.contains(name)
    }

    fn unloaded(&self, name: &str) -> bool {
        self.waiting.contains(name)
    }

    fn loaded_tools(&self) -> Vec<String> {
        Vec::new()
    }

    fn load(&self, _names: &[String]) {}

    fn load_refused(&self, result: &ToolResult) {
        let error = result.error.clone().unwrap_or_default();
        self.refused.lock().unwrap().push(error);
    }

    fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools
            .iter()
            .find(|tool| tool.spec().name == name)
            .cloned()
    }

    fn list(&self) -> Vec<Arc<dyn Tool>> {
        self.tools.clone()
    }

    fn canonical_name(&self, name: &str) -> String {
        name.to_lowercase()
    }

    fn authorize(&self, name: &str, context: &ToolContext) -> Option<String> {
        self.authorize.as_ref()?(name, context)
    }

    fn specs(&self) -> Vec<ToolSchema> {
        let specs = self.tools.iter().map(|tool| tool.spec());
        specs
            .map(|spec| ToolSchema {
                name: spec.name.clone(),
                description: spec.description.clone(),
                parameters: spec.parameters.clone(),
                defer_loading: None,
            })
            .collect()
    }

    fn static_specs(&self) -> Vec<ToolSchema> {
        self.specs()
    }

    fn waiting_specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }

    fn prepare(&self, call: &ToolCall) -> Result<PreparedCall, Box<ToolResult>> {
        let name = self.canonical_name(&call.name);
        let refuse = |error: String| {
            Err(Box::new(ToolResult {
                error: Some(error),
                ..ToolResult::default()
            }))
        };
        let Some(tool) = self.get(&name) else {
            return refuse(format!("Unknown tool: {name}"));
        };
        if self.waiting.contains(&name) {
            return refuse(format!("{name} waits"));
        }
        if call.args.get("broken") == Some(&Value::Bool(true)) {
            return refuse(format!("{name} has broken arguments"));
        }
        let mut call = ToolCall {
            name,
            ..call.clone()
        };
        let typo = call
            .args
            .as_object_mut()
            .and_then(|args| args.shift_remove("typo"));
        Ok(PreparedCall {
            call,
            tool,
            repaired: typo.is_some(),
        })
    }

    fn run(
        &self,
        prepared: PreparedCall,
        mut context: ToolContext,
    ) -> BoxFuture<'static, ToolResult> {
        if let Some(error) = self.authorize(&prepared.call.name, &context) {
            let result = ToolResult {
                error: Some(error),
                ..ToolResult::default()
            };
            return Box::pin(async move { result });
        }
        context.call_id = Some(prepared.call.id.as_str().into());
        let run = prepared.tool.execute(prepared.call.args, context);
        Box::pin(async move {
            let mut result = run.await.unwrap_or_else(|error| ToolResult {
                error: Some(error.message),
                ..ToolResult::default()
            });
            result.repaired = prepared.repaired.then_some(true);
            result
        })
    }
}
