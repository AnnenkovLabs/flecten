//! A registry that runs calls as they come: it repairs and checks nothing.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::message::Message;
use fl_events::provider::ToolSchema;
use fl_events::tool::ToolCall;
use fl_ports::{
    PreparedCall, ReshapeTool, Tool, ToolContext, ToolLimits, ToolLoading, ToolRegistry,
};

struct Tools(Vec<Arc<dyn Tool>>);

/// A registry over these tools.
pub fn registry(tools: Vec<Arc<dyn Tool>>) -> Arc<dyn ToolRegistry> {
    Arc::new(Tools(tools))
}

fn failed(error: String) -> ToolResult {
    ToolResult {
        error: Some(error),
        ..ToolResult::default()
    }
}

impl ToolRegistry for Tools {
    fn list(&self) -> Vec<Arc<dyn Tool>> {
        self.0.clone()
    }

    fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.0.iter().find(|tool| tool.spec().name == name).cloned()
    }

    fn specs(&self) -> Vec<ToolSchema> {
        self.0.iter().map(|tool| tool.spec().schema()).collect()
    }

    fn prepare(&self, call: &ToolCall) -> Result<PreparedCall, Box<ToolResult>> {
        let unknown = || Box::new(failed(format!("Unknown tool {}", call.name)));
        let tool = self.get(&call.name).ok_or_else(unknown)?;
        let args = tool.refine(call.args.clone()).map_err(|issues| {
            let issues: Vec<_> = issues.into_iter().map(|issue| issue.message).collect();
            Box::new(failed(issues.join("; ")))
        })?;
        let call = ToolCall {
            args,
            ..call.clone()
        };
        Ok(PreparedCall {
            call,
            tool,
            repaired: false,
        })
    }

    fn run(&self, call: PreparedCall, context: ToolContext) -> BoxFuture<'static, ToolResult> {
        let done = call.tool.execute(call.call.args, context);
        Box::pin(async move { done.await.unwrap_or_else(|error| failed(error.message)) })
    }

    fn authorize(&self, _: &str, _: &ToolContext) -> Option<String> {
        None
    }

    fn for_session(self: Arc<Self>, _: &[Message]) -> Arc<dyn ToolRegistry> {
        self
    }

    fn for_model(self: Arc<Self>, _: ToolLoading) -> Arc<dyn ToolRegistry> {
        self
    }

    fn keep_texts(self: Arc<Self>, _: &BTreeMap<String, String>) -> Arc<dyn ToolRegistry> {
        self
    }

    /// Leaves them out altogether, as no test calls a hidden tool.
    fn hide_specs(self: Arc<Self>, names: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        self.without(names)
    }

    fn reshape(self: Arc<Self>, change: ReshapeTool<'_>) -> Arc<dyn ToolRegistry> {
        let tools = self.0.iter();
        let changed = tools.map(|tool| change(tool).unwrap_or_else(|| tool.clone()));
        registry(changed.collect())
    }

    fn without(self: Arc<Self>, names: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        let left = self
            .0
            .iter()
            .filter(|tool| !names.contains(&tool.spec().name));
        registry(left.cloned().collect())
    }

    fn set_limits(&self, _: ToolLimits) {}

    fn waits(&self, _: &str) -> bool {
        false
    }

    fn unloaded(&self, _: &str) -> bool {
        false
    }

    fn loaded_tools(&self) -> Vec<String> {
        Vec::new()
    }

    fn load(&self, _: &[String]) {}

    fn load_refused(&self, _: &ToolResult) {}

    fn canonical_name(&self, name: &str) -> String {
        name.to_owned()
    }

    fn static_specs(&self) -> Vec<ToolSchema> {
        self.specs()
    }

    fn waiting_specs(&self) -> Vec<ToolSchema> {
        Vec::new()
    }
}
