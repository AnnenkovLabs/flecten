//! Connectors that come and go while a chat goes on.

use std::sync::Arc;

use fl_events::provider::ModelRequest;
use fl_ports::testing::{FakeTool, tool_limits};
use fl_ports::{Tool, ToolRegistry, ToolSource};
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::json;

use crate::support::*;

fn tools(connected: &str) -> Arc<dyn ToolRegistry> {
    let mut tool = FakeTool::new(connected, "");
    tool.spec.source = ToolSource::Mcp;
    tool.spec.group = Some("docs".to_owned());
    let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(FakeTool::new("read", "")), Arc::new(tool)];
    let mut options = RegistryOptions::new(tool_limits());
    options.deferred = true;
    Registry::new(tools, options)
}

#[tokio::test]
async fn the_next_message_says_what_came_and_went_and_the_start_of_the_request_stays() {
    let model = script(vec![text("One."), text("Two."), text("Three.")]);
    let project = Project::single(&model, Vec::new());
    lock(&project.options).tools = tools("mcp_docs_find");
    let chat = project.open().await;
    chat.run("Message 1").await;
    chat.session
        .update(Box::new(|options| options.tools = tools("mcp_docs_send")));
    chat.run("Message 2").await;
    chat.run("Message 3").await;

    let requests = model.requests();
    let last = |at: usize| said(requests[at].messages.last().unwrap());
    assert!(!last(0).contains("Connector tools"));
    let changed = last(1);
    let came = "Connector tools that appeared since your last message, ready to load by name with `tool_search`: mcp_docs_send.";
    assert!(changed.contains(came), "{changed}");
    assert!(changed.contains("Connector tools that are gone: mcp_docs_find."));
    assert!(!last(2).contains("Connector tools"));
    let listed = |request: &ModelRequest| json!(*request.tools).to_string();
    assert!(listed(&requests[0]).contains("mcp_docs_find"));
    assert_eq!(listed(&requests[1]), listed(&requests[0]));
}
