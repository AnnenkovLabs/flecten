//! `tool_search`: the tools that wait are only named until the model loads them.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use crate::tool_rank::{describe_tool, listing, named_groups, rank_tools};
use fl_base::{BoxFuture, Result, utf16};
use fl_events::{Message, ToolResult};
use fl_ports::{
    ArgumentIssue, Tool, ToolContext, ToolLoading, ToolPermission, ToolSource, ToolSpec,
};
use serde_json::{Value, json};

use crate::input::{at, issue, trim_key};
use crate::util;

pub use fl_ports::TOOL_SEARCH;
/// Tools whose description lists what is connected right now.
pub const LIVE_TEXT_TOOLS: [&str; 2] = [TOOL_SEARCH, "chats"];
/// Schemas loaded at once. Some APIs refuse a request with more than 128 tools, and the tools that
/// never wait need their share, so a further load puts the oldest one back to waiting.
pub const MAX_LOADED_TOOLS: usize = 80;
const MAX_NAMES: usize = 128;
/// Room for the names of all waiting tools; past it the largest groups are only counted.
const LISTING_CHARS: usize = 32_000;
const DEFAULT_LIMIT: usize = 5;
/// A query naming a group this small loads all of it.
pub(crate) const WHOLE_GROUP: usize = 8;
/// Chats saved before `tool_search` loaded tools through this name.
const LEGACY_CATALOG: &str = "tool_catalog";

/// The names of loaded tools, the oldest first.
pub(crate) type Loaded = Arc<Mutex<Vec<String>>>;

/// Waiting tools are not sent to the model until it loads them.
pub fn waits_for(spec: &ToolSpec, up_to: ToolLoading) -> bool {
    spec.source == ToolSource::Mcp || spec.loading.is_some_and(|loading| loading <= up_to)
}

fn names_of(value: Option<&Value>) -> Option<Vec<String>> {
    let items = value?.as_array().filter(|items| items.len() <= MAX_NAMES)?;
    items
        .iter()
        .map(|item| {
            let name = item.as_str()?;
            (1..=256)
                .contains(&utf16::len(name))
                .then(|| name.to_owned())
        })
        .collect()
}

fn add(names: &mut Vec<String>, name: &str) {
    if !names.iter().any(|known| known == name) {
        names.push(name.to_owned());
    }
}

/// Successful typed calls are durable state. Text from model summaries cannot load tools.
pub fn restored_tool_loads(messages: &[Message]) -> Vec<String> {
    let mut names = Vec::new();
    let mut legacy = BTreeMap::new();
    for message in messages {
        match message {
            Message::User(user) => {
                let Some(summary) = &user.context_summary else {
                    continue;
                };
                // The stored field keeps its first name, so older checkpoints restore.
                names = Vec::new();
                for name in summary.active_mcp_tools.iter().flatten().take(MAX_NAMES) {
                    add(&mut names, name);
                }
                legacy.clear();
            }
            Message::Assistant(assistant) => {
                for call in &assistant.tool_calls {
                    let activate = call.name == LEGACY_CATALOG
                        && util::text(&call.args, "operation") == Some("activate");
                    if let Some(activated) = names_of(call.args.get("names")).filter(|_| activate) {
                        legacy.insert(call.id.clone(), activated);
                    }
                }
            }
            Message::Tool(result) => {
                for name in result.loaded_tools.iter().flatten() {
                    add(&mut names, name);
                }
                if result.name != LEGACY_CATALOG {
                    continue;
                }
                let activated = legacy.remove(&result.tool_call_id);
                if result.is_error != Some(true) {
                    for name in activated.iter().flatten() {
                        add(&mut names, name);
                    }
                }
            }
        }
    }
    names
}

/// Adds to the loaded tools; past the limit the ones loaded first wait again.
pub(crate) fn load_tools(loaded: &Loaded, names: &[String]) {
    let mut loaded = loaded.lock().unwrap_or_else(PoisonError::into_inner);
    for name in names {
        add(&mut loaded, name);
    }
    let excess = loaded.len().saturating_sub(MAX_LOADED_TOOLS);
    loaded.drain(..excess);
}

/// The registry owns what is loaded; permissions and validation of loaded tools stay unchanged.
pub(crate) struct ToolSearch {
    spec: ToolSpec,
    waiting: Arc<Vec<Arc<dyn Tool>>>,
    ready: Arc<HashSet<String>>,
    loaded: Loaded,
}

impl ToolSearch {
    pub fn new(waiting: Vec<Arc<dyn Tool>>, ready: HashSet<String>, loaded: Loaded) -> Self {
        let mut spec = util::spec(&fl_base::schema!("tools/tool_search.json"));
        let description = fl_base::prompt!("tool-description-tool-search.md", trim);
        spec.description = format!("{description}\n\n{}", listing(&waiting, LISTING_CHARS));
        Self {
            spec,
            waiting: Arc::new(waiting),
            ready: Arc::new(ready),
            loaded,
        }
    }
}

impl Tool for ToolSearch {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, mut args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        trim_key(&mut args, "query");
        if util::text(&args, "query") == Some("") {
            return Err(vec![at("query", "Must not be empty")]);
        }
        if args.get("names").is_none() && args.get("query").is_none() {
            return Err(vec![issue(Vec::new(), "Pass names, query, or both.")]);
        }
        Ok(args)
    }

    fn permission(&self, _args: &Value) -> ToolPermission {
        ToolPermission::Free
    }

    fn execute(
        &self,
        args: Value,
        _context: ToolContext,
    ) -> BoxFuture<'static, Result<ToolResult>> {
        util::done(search(&args, &self.waiting, &self.ready, &self.loaded))
    }
}

fn search(
    args: &Value,
    waiting: &[Arc<dyn Tool>],
    ready: &HashSet<String>,
    loaded: &Loaded,
) -> ToolResult {
    let mut found: Vec<Arc<dyn Tool>> = Vec::new();
    let mut callable: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut take = |tool: &Arc<dyn Tool>| {
        if !found
            .iter()
            .any(|known| known.spec().name == tool.spec().name)
        {
            found.push(Arc::clone(tool));
        }
    };
    let names = args.get("names").and_then(Value::as_array);
    for name in names.into_iter().flatten().filter_map(Value::as_str) {
        if let Some(tool) = waiting.iter().find(|tool| tool.spec().name == name) {
            take(tool);
        } else if ready.contains(name) {
            add(&mut callable, name);
        } else {
            let closest: Vec<String> = rank_tools(waiting, name, 3)
                .iter()
                .map(|tool| tool.spec().name.clone())
                .collect();
            let hint = if closest.is_empty() {
                String::new()
            } else {
                format!(" Closest: {}.", closest.join(", "))
            };
            notes.push(format!("Unknown tool: {name}.{hint}"));
        }
    }
    if let Some(query) = util::text(args, "query") {
        let limit = util::int(args, "limit").map_or(DEFAULT_LIMIT, |limit| limit as usize);
        let mut matches = named_groups(waiting, query);
        matches.extend(rank_tools(waiting, query, limit));
        matches.iter().for_each(&mut take);
        if matches.is_empty() {
            notes.push(format!("No waiting tool matched \"{query}\"."));
        }
    }
    // Loading again would only move the tool in the request and cost the cached prefix.
    {
        let loaded = loaded.lock().unwrap_or_else(PoisonError::into_inner);
        found.retain(|tool| {
            let name = &tool.spec().name;
            let known = loaded.contains(name);
            if known {
                add(&mut callable, name);
            }
            !known
        });
    }
    for name in &callable {
        notes.push(format!("{name} is already available. Call it directly."));
    }
    let extra = found.len().saturating_sub(MAX_LOADED_TOOLS);
    if extra > 0 {
        notes.push(format!(
            "{extra} more tools matched and were not loaded. Ask for them by name or with a narrower query."
        ));
    }
    found.truncate(MAX_LOADED_TOOLS);
    let names: Vec<String> = found.iter().map(|tool| tool.spec().name.clone()).collect();
    load_tools(loaded, &names);
    let note = notes.join("\n");
    let ok = !names.is_empty() || !callable.is_empty();
    let mut data = json!({ "kind": TOOL_SEARCH, "loaded": names });
    if !note.is_empty() {
        data["note"] = note.clone().into();
    }
    let output: Vec<String> = std::iter::once(note)
        .chain(found.iter().map(|tool| describe_tool(tool.spec())))
        .filter(|part| !part.is_empty())
        .collect();
    ToolResult {
        ok,
        output: output.join("\n\n"),
        error: (!ok).then(|| "No tool was loaded.".into()),
        data: Some(data),
        ..ToolResult::default()
    }
}

/// The names a result of this file says it loaded.
pub(crate) fn loads_of(result: &ToolResult) -> Option<Vec<String>> {
    let data = result.data.as_ref()?;
    if data.get("kind")?.as_str()? != TOOL_SEARCH {
        return None;
    }
    names_of(data.get("loaded"))
}

/// The answer to a call of a tool that is still waiting: it is loaded by this very answer.
pub(crate) fn not_loaded(spec: &ToolSpec) -> ToolResult {
    let name = &spec.name;
    let error =
        format!("{name} was not loaded yet. It is loaded now: call it again with its parameters.");
    ToolResult {
        output: describe_tool(spec),
        data: Some(json!({
            "kind": TOOL_SEARCH,
            "loaded": [name],
            "note": error,
            "errorKind": "tool_not_loaded",
        })),
        error: Some(error),
        ..ToolResult::default()
    }
}
