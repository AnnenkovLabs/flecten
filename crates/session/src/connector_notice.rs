//! Tells the model when tools of connectors came, went or stopped working.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};

use fl_base::prompt;
use fl_base::strings::fill;
use fl_ports::{SessionOptions, TOOL_SEARCH, ToolRegistry, ToolSource};
use fl_proto::mcp::McpProblemKind;

/// What each chat saw last. It is held in memory, so a change across a restart is not said.
// shortcut: lost with the process, store it with the event of the run when that matters.
#[derive(Default)]
pub(crate) struct ConnectorNotices(Mutex<HashMap<String, Seen>>);

#[derive(Default)]
struct Seen {
    tools: Option<BTreeSet<String>>,
    trouble: String,
}

impl ConnectorNotices {
    /// One line for the next message, when something changed since the last one.
    pub fn notice(&self, options: &SessionOptions, session_id: &str) -> Option<String> {
        let tools = connector_tools(&*options.tools);
        let trouble = options
            .connector_trouble
            .as_ref()
            .map_or_else(String::new, |read| trouble_text(&read()));
        let mut chats = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let seen = chats.entry(session_id.to_owned()).or_default();
        let mut parts = Vec::new();
        if let Some(now) = tools {
            if let Some(before) = &seen.tools {
                let came = names(&now, before);
                let went = names(before, &now);
                if let Some(came) = came {
                    let text = prompt!("connectors-appeared.md", trim);
                    parts.push(fill(&text, &[("names", &came)]).into_owned());
                }
                if let Some(went) = went {
                    let text = prompt!("connectors-gone.md", trim);
                    parts.push(fill(&text, &[("names", &went)]).into_owned());
                }
            }
            seen.tools = Some(now);
        }
        if !trouble.is_empty() && trouble != seen.trouble {
            let text = prompt!("connectors-off.md", trim);
            parts.push(fill(&text, &[("servers", &trouble)]).into_owned());
        }
        seen.trouble = trouble;
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

/// `None` where no tool waits: every one stands in the request itself, so nothing has to be said.
fn connector_tools(tools: &dyn ToolRegistry) -> Option<BTreeSet<String>> {
    tools.get(TOOL_SEARCH)?;
    let tools = tools.list();
    let names = tools
        .iter()
        .filter(|tool| tool.spec().source == ToolSource::Mcp)
        .map(|tool| tool.spec().name.to_string());
    Some(names.collect())
}

/// Names of `now` that are not in `before`.
fn names(now: &BTreeSet<String>, before: &BTreeSet<String>) -> Option<String> {
    let new: Vec<&str> = now.difference(before).map(String::as_str).collect();
    (!new.is_empty()).then(|| new.join(", "))
}

fn trouble_text(servers: &BTreeMap<String, McpProblemKind>) -> String {
    let reasons: HashMap<String, String> =
        fl_base::json::parse_as(&prompt!("connector-reasons.json")).unwrap_or_default();
    let mut lines: Vec<String> = servers
        .iter()
        .map(|(server, kind)| {
            let reason = reasons
                .get(kind.as_str())
                .map_or("no answer", String::as_str);
            format!("{server} ({reason})")
        })
        .collect();
    lines.sort();
    lines.join(", ")
}
