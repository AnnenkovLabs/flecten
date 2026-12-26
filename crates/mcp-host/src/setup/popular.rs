//! The built-in list of servers, joined with the public registry.

use std::collections::HashSet;
use std::sync::LazyLock;

use fl_proto::mcp::{McpCatalog, McpDraft, McpDraftServer};

use super::draft::{draft_id, finish_draft};
use super::registry::search_registry;
use super::source::{Which, installed};

static POPULAR: LazyLock<Vec<McpDraft>> =
    LazyLock::new(|| fl_base::json::from_str(include_str!("popular.json")).unwrap_or_default());

/// The built-in servers, marked with what is not installed here.
pub fn popular_drafts(which: Which<'_>) -> Vec<McpDraft> {
    POPULAR
        .iter()
        .filter_map(|draft| finish_draft(draft.clone(), which))
        .collect()
}

/// What makes two entries the same server: the address, or the program without package versions.
fn identity(draft: &McpDraft) -> String {
    match &draft.server {
        McpDraftServer::Remote { url, .. } => url.strip_suffix('/').unwrap_or(url).to_owned(),
        McpDraftServer::Local { command, args, .. } => {
            let unversioned = args.iter().map(|arg| match arg.rfind('@') {
                Some(at) if at > 0 => &arg[..at],
                _ => arg,
            });
            let words: Vec<&str> = std::iter::once(command.as_str())
                .chain(unversioned)
                .collect();
            serde_json::to_string(&words).unwrap_or_default()
        }
    }
}

/// A pasted server that is one of ours gets its proper name and description, unless the person
/// named it.
pub(crate) fn introduced(mut draft: McpDraft, which: Which<'_>) -> McpDraft {
    let same = identity(&draft);
    let ours = popular_drafts(which)
        .into_iter()
        .find(|entry| identity(entry) == same);
    if let Some(ours) = ours.filter(|ours| draft.name.to_lowercase() == ours.id) {
        draft.name = ours.name;
        draft.description = draft.description.or(ours.description);
    }
    draft
}

fn matching(all: &[McpDraft], needle: &str) -> Vec<McpDraft> {
    let has = |text: &str| text.to_lowercase().contains(needle);
    all.iter()
        .filter(|draft| {
            has(&draft.name) || has(&draft.id) || draft.description.as_deref().is_some_and(has)
        })
        .cloned()
        .collect()
}

fn merge(all: &[McpDraft], entries: &mut Vec<McpDraft>, found: Vec<McpDraft>) {
    let known: HashSet<String> = all.iter().map(identity).collect();
    let mut taken: HashSet<String> = all.iter().map(|draft| draft.id.clone()).collect();
    for mut draft in found {
        if known.contains(&identity(&draft)) {
            continue;
        }
        draft.id = draft_id(&draft.id, &taken);
        taken.insert(draft.id.clone());
        entries.push(draft);
    }
}

/// The built-in list filtered by `query`, followed by what the registry knows.
pub async fn mcp_catalog(query: &str) -> McpCatalog {
    let needle = fl_base::strings::trim(query).to_lowercase();
    let all = popular_drafts(&installed);
    let mut entries = matching(&all, &needle);
    if needle.is_empty() {
        return McpCatalog {
            entries,
            registry: true,
        };
    }
    match search_registry(query).await {
        Ok(found) => {
            merge(&all, &mut entries, found);
            McpCatalog {
                entries,
                registry: true,
            }
        }
        Err(_) => McpCatalog {
            entries,
            registry: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::setup::registry::parse_registry_answer;

    #[test]
    fn the_registry_adds_only_servers_that_the_built_in_list_lacks() {
        let entry = |url: &str| {
            json!({
                "server": { "name": "io.x/linear", "remotes": [{ "type": "streamable-http", "url": url }] },
                "_meta": { "io.modelcontextprotocol.registry/official": { "status": "active" } },
            })
        };
        let entries = [
            entry("https://mcp.linear.app/mcp/"),
            entry("https://other.example/mcp"),
        ];
        let answer = json!({ "servers": entries });
        let found = parse_registry_answer(&answer.to_string(), &|_| true).expect("an answer");
        let all = popular_drafts(&|_| true);
        let mut entries = matching(&all, "linear");
        merge(&all, &mut entries, found);
        let ids: Vec<&str> = entries.iter().map(|draft| draft.id.as_str()).collect();
        assert_eq!(ids, ["linear", "linear-2"]);
    }
}
