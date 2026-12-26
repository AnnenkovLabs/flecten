//! The building blocks of a draft: placeholders, ids, and the checks every draft passes.

use std::collections::HashSet;

use fl_base::paths::home_dir;
use fl_config::McpServerConfig;
use fl_proto::Validate;
use fl_proto::mcp::{McpDraft, McpDraftServer, McpField};
use indexmap::IndexMap;

use super::source::Which;

/// Replaces every token in one pass: text that came from a replacement is never expanded again.
pub(crate) fn substitute(text: &str, pairs: &[(String, String)]) -> String {
    let Some(((token, value), rest)) = pairs.split_first() else {
        return text.to_owned();
    };
    if token.is_empty() {
        return substitute(text, rest);
    }
    let parts: Vec<String> = text
        .split(token.as_str())
        .map(|part| substitute(part, rest))
        .collect();
    parts.join(value)
}

/// The bodies of every `open ... }` in the text.
pub(crate) fn braced<'a>(text: &'a str, open: &str) -> Vec<&'a str> {
    let starts = text
        .char_indices()
        .map(|(at, _)| at)
        .filter(|&at| text[at..].starts_with(open));
    starts
        .filter_map(|at| {
            let body = &text[at + open.len()..];
            body.find('}').map(|end| &body[..end])
        })
        .collect()
}

pub(crate) fn token_of(key: &str) -> String {
    format!("${{{key}}}")
}

/// Adds a field and returns its key. The same definition is shared, another one gets a suffix.
pub(crate) fn add_field(fields: &mut IndexMap<String, McpField>, field: McpField) -> String {
    let mut index = 1;
    loop {
        let key = if index == 1 {
            field.key.clone()
        } else {
            format!("{}_{index}", field.key)
        };
        let Some(present) = fields.get(&key) else {
            fields.insert(
                key.clone(),
                McpField {
                    key: key.clone(),
                    ..field
                },
            );
            return key;
        };
        if (McpField {
            key: field.key.clone(),
            ..present.clone()
        }) == field
        {
            return key;
        }
        index += 1;
    }
}

/// A free id made of the ascii letters and digits of `name`.
pub fn draft_id(name: &str, taken: &HashSet<String>) -> String {
    let mut id = String::new();
    let mut gap = false;
    for char in name.chars() {
        let lower = char.to_ascii_lowercase();
        if matches!(lower, 'a'..='z' | '0'..='9' | '-' | '_') {
            if gap && !id.is_empty() && !id.ends_with('-') {
                id.push('-');
            }
            id.push(lower);
            gap = false;
        } else {
            gap = true;
        }
    }
    let trimmed = id.trim_matches('-');
    let cut = trimmed[..trimmed.len().min(40)].trim_matches('-');
    let base = if cut.is_empty() { "server" } else { cut };
    let mut unique = base.to_owned();
    let mut index = 2;
    while taken.contains(&unique) {
        unique = format!("{base}-{index}");
        index += 1;
    }
    unique
}

/// `~/x` as a path in the home folder.
pub fn expand_home(value: &str) -> String {
    match value.strip_prefix('~') {
        Some(rest) if rest.starts_with('/') => format!("{}{rest}", home_dir().display()),
        _ => value.to_owned(),
    }
}

fn host_of(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    url.host_str()
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
}

/// Fills in what follows from the server and validates the draft.
pub(crate) fn finish_draft(mut draft: McpDraft, which: Which<'_>) -> Option<McpDraft> {
    draft.missing = None;
    match &draft.server {
        McpDraftServer::Remote { url, .. } => {
            if draft.publisher.is_none() {
                draft.publisher =
                    host_of(url).map(|host| fl_base::utf16::head(&host, 256).to_owned());
            }
        }
        // A relative path or a placeholder cannot be looked up from here.
        McpDraftServer::Local { command, .. } => {
            let unknowable =
                command.starts_with("./") || command.starts_with("../") || command.contains("${");
            if !unknowable && !which(&expand_home(command)) {
                draft.missing = Some(command.clone());
            }
        }
    }
    draft.publisher = draft.publisher.filter(|publisher| !publisher.is_empty());
    draft.validate("").ok()?;
    Some(draft)
}

fn bare(url: &str) -> &str {
    url.strip_suffix('/').unwrap_or(url)
}

/// Whether a saved server is the one of this draft.
pub fn same_server(draft: &McpDraft, config: &McpServerConfig) -> bool {
    match (&draft.server, config) {
        (McpDraftServer::Remote { url, .. }, McpServerConfig::Http(http)) => {
            bare(&http.url) == bare(url)
        }
        (McpDraftServer::Local { command, args, .. }, McpServerConfig::Stdio(stdio)) => {
            let filled = args.iter().any(|arg| {
                draft
                    .fields
                    .iter()
                    .any(|field| arg.contains(&token_of(&field.key)))
            });
            !filled
                && expand_home(command) == expand_home(&stdio.command)
                && args
                    .iter()
                    .map(|arg| expand_home(arg))
                    .eq(stdio.args.iter().map(|arg| expand_home(arg)))
        }
        _ => false,
    }
}
