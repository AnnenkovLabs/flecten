//! Loading tools natively: waiting tools go out deferred, and a load is a reference in the history,
//! so the cached prefix survives it.
//! <https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool#custom-tool-search-implementation>

use std::collections::HashSet;

use fl_events::message::Message;
use fl_events::provider::ModelRequest;
use fl_provider_wire::ProviderRuntime;

use crate::compat::{api_model, host_of, model_compat};
use crate::model_family::claude_version;
use crate::tool_order::SentTool;

/// The tools to send, and the names that a reference may point at.
pub(super) struct AnthropicTools<'a> {
    pub tools: Vec<SentTool<'a>>,
    pub references: HashSet<&'a str>,
}

/// Claude 4.5 and later load tools by reference.
fn loads_by_reference(model_id: &str) -> bool {
    claude_version(model_id).is_some_and(|version| version.at_least(4, 5))
}

pub(super) fn anthropic_tools<'a>(
    request: &'a ModelRequest,
    runtime: &ProviderRuntime,
) -> AnthropicTools<'a> {
    let deferred = request.deferred_tools.as_deref().unwrap_or_default();
    let model = runtime.model_config(&request.model);
    let is_native = model_compat(model, |compat| compat.defer_tools).unwrap_or_else(|| {
        host_of(&runtime.base_url).as_deref() == Some("api.anthropic.com")
            && loads_by_reference(api_model(request))
    });
    if !is_native || deferred.is_empty() {
        return AnthropicTools {
            tools: request.tools.iter().map(SentTool::from).collect(),
            references: HashSet::new(),
        };
    }
    let waiting: HashSet<&str> = deferred.iter().map(|tool| tool.name.as_str()).collect();
    let references: HashSet<&str> = request
        .messages
        .iter()
        .filter_map(Message::as_tool)
        .flat_map(|message| message.loaded_tools.iter().flatten())
        .map(String::as_str)
        .filter(|name| waiting.contains(name))
        .collect();
    let is_waiting = |name: &str| waiting.contains(name);
    // Loaded, with no reference left in the history after a compaction: an ordinary tool now.
    let plain: HashSet<&str> = request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .filter(|name| is_waiting(name) && !references.contains(name))
        .collect();
    let is_plain = |name: &str| plain.contains(name);
    let own = request
        .tools
        .iter()
        .filter(|tool| !is_waiting(&tool.name) || is_plain(&tool.name))
        .map(SentTool::from);
    let late = deferred
        .iter()
        .filter(|tool| !is_plain(&tool.name))
        .map(|schema| SentTool {
            schema,
            deferred: true,
        });
    AnthropicTools {
        tools: own.chain(late).collect(),
        references,
    }
}
