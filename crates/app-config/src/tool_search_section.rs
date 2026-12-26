use fl_base::{prompt, strings::locale_compare};
use fl_ports::{TOOL_SEARCH, ToolRegistry, ToolSource, ToolSpec};
use indexmap::IndexMap;

/// Id of the prompt section, which is required and frozen for an open chat.
pub const TOOL_SEARCH_SECTION_ID: &str = "tool-search";
const SHOWN_GROUPS: usize = 2;
/// Grab bags whose name says nothing about what is in them.
const CATCH_ALL: [&str; 2] = ["flecten", "other"];

fn line(group: &str, first: &ToolSpec) -> String {
    let name = &first.name;
    // A server writes its own descriptions, so they stay out of the system prompt.
    if first.source == ToolSource::Mcp {
        return format!("- {group}, a connected server, for example `{name}`.");
    }
    let purpose = first.description.split('\n').next().unwrap_or_default();
    let purpose = purpose.split(". ").next().unwrap_or_default();
    let end = if purpose.ends_with('.') { "" } else { "." };
    format!("- {group}, for example `{name}`: {purpose}{end}")
}

/// Servers the user connected come first, then the groups holding the most.
fn telling(tools: &dyn ToolRegistry) -> Vec<String> {
    let mut groups: IndexMap<String, Vec<ToolSpec>> = IndexMap::new();
    for waiting in tools.waiting_specs() {
        if let Some(tool) = tools.get(&waiting.name) {
            let spec = tool.spec();
            if spec.opens_with.is_some() {
                continue;
            }
            let group = spec.group.clone().unwrap_or_else(|| "other".to_owned());
            groups.entry(group).or_default().push(spec.clone());
        }
    }
    let rank = |group: &str, specs: &[ToolSpec]| match specs.first().map(|s| s.source) {
        Some(ToolSource::Mcp) => 0,
        _ if CATCH_ALL.contains(&group) => 2,
        _ => 1,
    };
    let mut groups: Vec<(String, Vec<ToolSpec>)> = groups.into_iter().collect();
    groups.sort_by(|(a, left), (b, right)| {
        rank(a, left)
            .cmp(&rank(b, right))
            .then(right.len().cmp(&left.len()))
            .then_with(|| locale_compare(a, b))
    });
    let shown = groups.into_iter().take(SHOWN_GROUPS);
    shown
        .filter_map(|(group, specs)| Some(line(&group, specs.first()?)))
        .collect()
}

/// The text of the section, present while something waits behind `tool_search` in this chat.
pub fn tool_search_section(tools: &dyn ToolRegistry, frontier: bool) -> Option<String> {
    tools.get(TOOL_SEARCH)?;
    let mut text = prompt!("tool-search-section.md", trim).into_owned();
    // Frontier models read the names well; the others are shown what some groups are for.
    let groups = if frontier { Vec::new() } else { telling(tools) };
    if !groups.is_empty() {
        let shown = prompt!("tool-search-groups.md", trim);
        text.push_str("\n\n");
        text.push_str(&shown.replace("{{groups}}", &groups.join("\n")));
    }
    Some(text)
}
