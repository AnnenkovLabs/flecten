//! How a waiting tool reads once loaded, which tools a query finds, and the list of those that wait.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use fl_base::strings::{locale_compare, shared_limit};
use fl_base::utf16;
use fl_ports::{Tool, ToolSpec};
use fl_text::{is_stopword, tokenize_identifier_terms};
use serde_json::{Map, Value};

use crate::tool_search::WHOLE_GROUP;

fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn type_of(schema: &Map<String, Value>) -> String {
    let join = |items: &[Value], by: &str| items.iter().map(plain).collect::<Vec<_>>().join(by);
    if let Some(options) = schema.get("enum").and_then(Value::as_array) {
        return join(options, " | ");
    }
    if let Some(constant) = schema.get("const") {
        return plain(constant);
    }
    let branches = schema.get("anyOf").or_else(|| schema.get("oneOf"));
    if let Some(branches) = branches.and_then(Value::as_array) {
        let types: Vec<String> = branches
            .iter()
            .filter_map(Value::as_object)
            .map(type_of)
            .collect();
        return types.join(" or ");
    }
    match schema.get("type") {
        Some(Value::String(kind)) if kind == "array" => {
            match schema.get("items").and_then(Value::as_object) {
                Some(items) => format!("array of {}", type_of(items)),
                None => kind.clone(),
            }
        }
        Some(Value::Array(kinds)) => join(kinds, " or "),
        Some(kind) => plain(kind),
        None => "value".into(),
    }
}

/// The name of each parameter line with the line.
fn parameter_lines(schema: &Map<String, Value>, indent: &str, out: &mut Vec<(String, String)>) {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    let required = schema.get("required").and_then(Value::as_array);
    let empty = Map::new();
    for (name, value) in properties {
        let field = value.as_object().unwrap_or(&empty);
        let needed = required.is_some_and(|names| names.iter().any(|entry| entry == name.as_str()));
        let need = if needed { "required" } else { "optional" };
        let text = field
            .get("description")
            .and_then(Value::as_str)
            .map_or_else(String::new, |text| format!(": {text}"));
        let head = format!("{indent}- {name} ");
        let line = format!("{head}({}, {need}){text}", type_of(field));
        out.push((head, line));
        let inner = match field.get("items").and_then(Value::as_object) {
            Some(items) if field.get("type").is_some_and(|kind| kind == "array") => items,
            _ => field,
        };
        parameter_lines(inner, &format!("{indent}  "), out);
    }
}

fn parameters_of(spec: &ToolSpec) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    parameter_lines(&spec.parameters, "", &mut lines);
    lines
}

/// Name, full description and parameters, as the model reads them after a load.
pub fn describe_tool(spec: &ToolSpec) -> String {
    let lines: Vec<String> = parameters_of(spec)
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    let parameters = if lines.is_empty() {
        "Parameters: none.".to_owned()
    } else {
        format!("Parameters:\n{}", lines.join("\n"))
    };
    format!("## {}\n\n{}\n\n{parameters}", spec.name, spec.description)
}

pub(crate) fn words(query: &str) -> impl Iterator<Item = String> {
    query
        .to_lowercase()
        .split(' ')
        .map(str::to_owned)
        .collect::<Vec<_>>()
        .into_iter()
}

pub(crate) fn query_terms(query: &str) -> Vec<String> {
    let mut terms = tokenize_identifier_terms(query);
    if terms.is_empty() {
        terms = words(query).collect();
    }
    let mut seen = HashSet::new();
    terms.retain(|word| !word.is_empty() && !is_stopword(word) && seen.insert(word.clone()));
    terms
}

fn score(spec: &ToolSpec, terms: &[String]) -> u32 {
    let name = spec.name.to_lowercase();
    let name_words = tokenize_identifier_terms(&spec.name);
    let group = spec.group.as_deref().unwrap_or_default().to_lowercase();
    let text = spec.description.to_lowercase();
    let lines = parameters_of(spec);
    let names: Vec<&str> = lines.iter().map(|(head, _)| head.as_str()).collect();
    let names = names.join(" ").to_lowercase();
    let lines: Vec<&str> = lines.iter().map(|(_, line)| line.as_str()).collect();
    let args = lines.join(" ").to_lowercase();
    terms
        .iter()
        .map(|term| {
            let term = term.as_str();
            let mut total = 0;
            if name == term {
                total += 100;
            } else if name_words.iter().any(|word| word == term) {
                total += 10;
            } else if name.contains(term)
                // A plural or a longer form of a name word, such as "panes" for "pane".
                || name_words
                    .iter()
                    .any(|word| word.len() > 2 && term.starts_with(word.as_str()))
            {
                total += 6;
            }
            if group.contains(term) {
                total += 4;
            }
            if text.contains(term) {
                total += 3;
            }
            if names.contains(term) {
                total += 2;
            } else if args.contains(term) {
                total += 1;
            }
            total
        })
        .sum()
}

/// The tools that match a query best.
pub fn rank_tools(tools: &[Arc<dyn Tool>], query: &str, limit: usize) -> Vec<Arc<dyn Tool>> {
    let terms = query_terms(query);
    let mut ranked: Vec<(u32, &Arc<dyn Tool>)> = tools
        .iter()
        .map(|tool| (score(tool.spec(), &terms), tool))
        .filter(|(score, _)| *score > 0)
        .collect();
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| locale_compare(&a.1.spec().name, &b.1.spec().name))
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, tool)| Arc::clone(tool))
        .collect()
}

/// The small groups a query names, whole: they are usually used together.
pub(crate) fn named_groups(tools: &[Arc<dyn Tool>], query: &str) -> Vec<Arc<dyn Tool>> {
    let named_words: HashSet<String> = query_terms(query).into_iter().chain(words(query)).collect();
    let group = |tool: &Arc<dyn Tool>| {
        tool.spec().group.clone().filter(|group| {
            named_words.contains(group) || named_words.contains(&format!("{group}s"))
        })
    };
    let mut sizes = BTreeMap::new();
    for name in tools.iter().filter_map(group) {
        *sizes.entry(name).or_insert(0) += 1;
    }
    tools
        .iter()
        .filter(|tool| group(tool).is_some_and(|name| sizes[&name] <= WHOLE_GROUP))
        .cloned()
        .collect()
}

/// Every waiting tool by name under its group or MCP server, and nothing else about it. When that
/// takes too much room, the longest groups name as many tools as fit and say how many remain.
pub fn listing(tools: &[Arc<dyn Tool>], space: usize) -> String {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for tool in tools {
        let spec = tool.spec();
        let group = spec.group.as_deref().unwrap_or("other");
        groups.entry(group).or_default().push(&spec.name);
    }
    let mut lines: Vec<(&str, Vec<&str>)> = groups.into_iter().collect();
    lines.sort_by(|a, b| locale_compare(a.0, b.0));
    for (_, names) in &mut lines {
        names.sort_unstable();
    }
    let lengths: Vec<usize> = lines
        .iter()
        .map(|(_, names)| utf16::len(&names.join(", ")))
        .collect();
    let limit = shared_limit(&lengths, space).map_or(usize::MAX, |limit| limit + 2);
    lines
        .iter()
        .map(|(group, names)| {
            let mut used = 0;
            let shown: Vec<&str> = names
                .iter()
                .copied()
                .filter(|name| {
                    used += utf16::len(name) + 2;
                    used <= limit
                })
                .collect();
            let rest = names.len() - shown.len();
            let more = if rest == 0 {
                String::new()
            } else {
                let and = if shown.is_empty() { "" } else { ", and " };
                format!("{and}{rest} more, found by `query`")
            };
            format!("- {group}: {}{more}", shown.join(", "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}
