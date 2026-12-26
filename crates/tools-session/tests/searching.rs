//! Which tools `tool_search` loads, and in which order the model sees them.

use std::sync::Arc;

use fl_events::Message;
use fl_ports::testing::{FakeTool, tool_context, tool_limits};
use fl_ports::{Tool, ToolLoading, ToolRegistry, ToolSource};
use fl_tools_session::{Registry, RegistryOptions, restored_tool_loads};
use serde_json::{Value, json};

use crate::registry::{call, deferred, names, run, waiting};

fn connector(name: &str, group: &str) -> Arc<dyn Tool> {
    let mut tool = FakeTool::new(name, "");
    tool.spec.source = ToolSource::Mcp;
    tool.spec.group = Some(group.to_owned());
    Arc::new(tool)
}

fn common(name: &str, group: &str) -> Arc<dyn Tool> {
    let mut tool = FakeTool::new(name, "");
    tool.spec.loading = Some(ToolLoading::Common);
    tool.spec.group = Some(group.to_owned());
    Arc::new(tool)
}

fn tools() -> Arc<dyn ToolRegistry> {
    let mut options = RegistryOptions::new(tool_limits());
    options.deferred = true;
    options.waits_up_to = ToolLoading::Common;
    let tools = vec![
        Arc::new(FakeTool::new("read", "")) as Arc<dyn Tool>,
        common("worktree_create", "worktree"),
        waiting("schedule_list", "schedule"),
        connector("mcp_docs_find", "docs"),
    ];
    Registry::new(tools, options)
}

async fn search(tools: &dyn ToolRegistry, args: Value) -> fl_events::ToolResult {
    let dir = fl_base::testing::temp_dir();
    run(tools, call("tool_search", args), tool_context(dir.as_ref())).await
}

fn listing(tools: &dyn ToolRegistry) -> String {
    let search = tools.get("tool_search").unwrap();
    search.spec().description.clone()
}

#[tokio::test]
async fn a_load_goes_to_the_end_and_changes_nothing_before_it() {
    let tools = tools();
    let listed = listing(&*tools);
    for group in [
        "- docs: mcp_docs_find\n- schedule: schedule_list\n",
        "- worktree: worktree_create",
    ] {
        assert!(listed.contains(group), "{listed}");
    }
    let found = json!({ "names": ["schedule_lists"], "query": "worktree" });
    let found = search(&*tools, found).await;
    let closest = "Unknown tool: schedule_lists. Closest: schedule_list";
    assert!(found.output.contains(closest), "{}", found.output);
    assert_eq!(names(&*tools), ["read", "tool_search", "worktree_create"]);
    let fixed = tools.static_specs();
    search(&*tools, json!({ "names": ["mcp_docs_find"] })).await;
    let all = ["read", "tool_search", "worktree_create", "mcp_docs_find"];
    assert_eq!(names(&*tools), all);
    let again = search(&*tools, json!({ "names": ["worktree_create"] })).await;
    assert!(again.ok);
    assert_eq!(again.data.unwrap()["loaded"], json!([]));
    assert_eq!(names(&*tools), all);
    assert_eq!(tools.static_specs(), fixed);
    assert_eq!(listing(&*tools), listed);
}

#[tokio::test]
async fn the_name_of_a_small_group_loads_all_of_it() {
    let all = ["worktree_a", "worktree_b", "worktree_c"];
    let tools = deferred(all.iter().map(|name| waiting(name, "worktree")).collect());
    search(&*tools, json!({ "query": "worktree", "limit": 1 })).await;
    let mut loaded = tools.loaded_tools();
    loaded.sort();
    assert_eq!(loaded, all);
}

#[test]
fn a_reopened_chat_has_the_tools_it_loaded_and_the_ones_of_old_versions() {
    let history: Vec<Message> = serde_json::from_value(json!([
        { "role": "user", "content": "summary", "contextSummary": {
            "page": 1, "activeMcpTools": ["mcp_a"],
            "fields": { "changed": "", "where": "", "rules": "", "next": "", "risks": "" },
        } },
        { "role": "assistant", "content": "", "reasoning": "", "toolCalls": [
            { "id": "old", "name": "tool_catalog", "args": { "operation": "activate", "names": ["mcp_b"] } },
            { "id": "bad", "name": "tool_catalog", "args": { "operation": "activate", "names": ["mcp_c"] } },
        ] },
        { "role": "tool", "toolCallId": "old", "name": "tool_catalog", "content": "ok" },
        { "role": "tool", "toolCallId": "bad", "name": "tool_catalog", "content": "no", "isError": true },
        { "role": "tool", "toolCallId": "new", "name": "x", "content": "", "loadedTools": ["schedule_list"] },
    ]))
    .unwrap();
    let loads = restored_tool_loads(&history);
    assert_eq!(loads, ["mcp_a", "mcp_b", "schedule_list"]);
    // A tool that is not connected any more is no loaded one.
    let session = tools().for_session(&history);
    assert_eq!(session.loaded_tools(), ["schedule_list"]);
}

#[tokio::test]
async fn a_tool_that_another_opens_waits_for_it_and_is_not_offered() {
    let opens = |with: &str| {
        let mut tool = FakeTool::new("page_go", "");
        tool.spec.opens_with = Some(with.to_owned());
        vec![
            Arc::new(FakeTool::new("page_open", "")) as Arc<dyn Tool>,
            Arc::new(tool),
        ]
    };
    let tools: Arc<dyn ToolRegistry> =
        Registry::new(opens("page_open"), RegistryOptions::new(tool_limits()));
    // It waits without deferred loading too, in every chat for itself.
    assert_eq!(names(&*tools), ["page_open"]);
    let chat = Arc::clone(&tools).for_session(&[]);
    let mut result = fl_events::ToolResult::ok(String::new());
    result.data = Some(json!({ "kind": "tool_search", "loaded": ["page_go"] }));
    result.ok = false;
    chat.load_opened("page_open", &result);
    assert_eq!(names(&*chat), ["page_open"]);
    result.ok = true;
    chat.load_opened("page_open", &result);
    assert_eq!(names(&*chat), ["page_open", "page_go"]);
    assert_eq!(names(&*tools), ["page_open"]);
    // Without the tool that opens it, it is an ordinary tool.
    let alone = Registry::new(opens("other"), RegistryOptions::new(tool_limits()));
    assert_eq!(names(&*alone), ["page_open", "page_go"]);
}
