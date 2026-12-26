//! Recognizes whatever a person pastes.

use fl_base::{strings, utf16};
use fl_proto::mcp::McpDraft;

use super::adders::is_http_url;
use super::command::command_drafts;
use super::config_json::{config_drafts, parse_json};
use super::config_toml::toml_drafts;
use super::links::link_drafts;
use super::popular::introduced;
use super::source::{DraftContext, ServerSource, server_draft};

const MAX_INPUT: usize = 200_000;
/// Deeper nesting than any real configuration; the parsers recurse.
const MAX_DEPTH: usize = 128;

fn url_drafts(text: &str, context: &mut DraftContext<'_>) -> Option<Vec<McpDraft>> {
    if !is_http_url(text) || text.contains([' ', '\n', '\t']) || url::Url::parse(text).is_err() {
        return None;
    }
    let source = ServerSource {
        url: Some(text.to_owned()),
        ..ServerSource::default()
    };
    Some(server_draft(source, context).into_iter().collect())
}

fn too_deep(text: &str) -> bool {
    let mut depth = 0usize;
    text.bytes().any(|byte| {
        match byte {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth > MAX_DEPTH
    })
}

/// Unknown text gives no drafts.
pub fn detect_mcp(text: &str, context: &mut DraftContext<'_>) -> Vec<McpDraft> {
    let source = strings::trim(text);
    if utf16::len(text) > MAX_INPUT || source.is_empty() || too_deep(source) {
        return Vec::new();
    }
    let drafts = link_drafts(source, context)
        .or_else(|| parse_json(source).map(|value| config_drafts(&value, context, None)))
        .or_else(|| toml_drafts(source, context))
        .or_else(|| url_drafts(source, context))
        .or_else(|| command_drafts(source, context))
        .unwrap_or_default();
    drafts
        .into_iter()
        .map(|draft| introduced(draft, context.which))
        .collect()
}
