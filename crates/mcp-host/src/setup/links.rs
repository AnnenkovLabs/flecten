//! Install links of other programs.

use base64::Engine;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use fl_proto::mcp::McpDraft;
use indexmap::IndexMap;
use serde_json::{Map, Value};
use url::Url;

use super::config_json::{config_drafts, parse_json};
use super::source::{DraftContext, ServerSource, server_draft};

const CURSOR_LINKS: [&str; 4] = [
    "cursor://anysphere.cursor-deeplink/mcp/install",
    "lmstudio://add_mcp",
    "https://cursor.com/install-mcp",
    "https://cursor.com/en/install-mcp",
];

fn one(source: ServerSource, context: &mut DraftContext<'_>) -> Vec<McpDraft> {
    server_draft(source, context).into_iter().collect()
}

/// Reads base64 of either alphabet and skips whatever does not belong to it.
fn decode_base64(value: &str) -> Option<Map<String, Value>> {
    let config = GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true);
    let engine = GeneralPurpose::new(&alphabet::STANDARD, config);
    // A `+` that was not percent-encoded arrives as a space.
    let mut clean: String = value
        .chars()
        .map(|char| match char {
            ' ' | '-' => '+',
            '_' => '/',
            other => other,
        })
        .take_while(|char| *char != '=')
        .filter(|char| char.is_ascii_alphanumeric() || matches!(char, '+' | '/'))
        .collect();
    if clean.len() % 4 == 1 {
        clean.pop();
    }
    parse_json(&String::from_utf8_lossy(&engine.decode(clean).ok()?))
}

/// `decodeURIComponent`: nothing for a broken escape or bytes that are not text.
fn decode_component(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut out = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let hex = part.get(..2)?;
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        out.push(u8::from_str_radix(hex, 16).ok()?);
        out.extend_from_slice(&part.as_bytes()[2..]);
    }
    String::from_utf8(out).ok()
}

/// Cursor allows the whole line in `command`.
fn split_command(mut config: Map<String, Value>, context: &DraftContext<'_>) -> Map<String, Value> {
    let Some(command) = config.get("command").and_then(Value::as_str) else {
        return config;
    };
    if config.contains_key("args") {
        return config;
    }
    let words = context
        .shell
        .command_line(command)
        .map(|line| line.words)
        .unwrap_or_default();
    if words.len() >= 2 {
        config.insert("command".into(), words[0].clone().into());
        config.insert("args".into(), words[1..].into());
    }
    config
}

fn goose(params: &[(String, String)], context: &mut DraftContext<'_>) -> Vec<McpDraft> {
    let first = |key: &str| {
        params
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    };
    let all = |key: &'static str| {
        params
            .iter()
            .filter(move |(name, _)| name == key)
            .map(|(_, value)| value)
    };
    let filled = |key: &str| first(key).filter(|value| !value.is_empty());
    let name = filled("name").or_else(|| filled("id"));
    let description = first("description");
    if first("type").as_deref() == Some("streamable_http") {
        let source = ServerSource {
            name,
            description,
            url: first("url"),
            ..ServerSource::default()
        };
        return one(source, context);
    }
    let mut env = IndexMap::new();
    let mut notes = IndexMap::new();
    for entry in all("env") {
        let (key, note) = entry.split_once('=').unwrap_or((entry, ""));
        if !key.is_empty() {
            env.insert(key.to_owned(), String::new());
            notes.insert(key.to_owned(), note.to_owned());
        }
    }
    let source = ServerSource {
        name,
        description,
        command: first("cmd"),
        args: all("arg").cloned().collect(),
        env,
        notes,
        ..ServerSource::default()
    };
    one(source, context)
}

/// Drafts of an install link, or nothing when the text is not one.
pub(crate) fn link_drafts(text: &str, context: &mut DraftContext<'_>) -> Option<Vec<McpDraft>> {
    let link = Url::parse(text).ok()?;
    let params: Vec<(String, String)> = link.query_pairs().into_owned().collect();
    let param = |key: &str| {
        params
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    let name = param("name").filter(|name| !name.is_empty());
    let scheme = link.scheme();
    let host = link.host_str().unwrap_or_default();
    let port = link
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let base = format!("{scheme}://{host}{port}{}", link.path());
    if CURSOR_LINKS.contains(&base.as_str()) {
        let config = decode_base64(param("config").unwrap_or_default());
        return Some(config.map_or_else(Vec::new, |config| {
            let config = split_command(config, context);
            config_drafts(&config, context, name)
        }));
    }
    let app_link = ["vscode", "vscode-insiders"].contains(&scheme) && link.path() == "mcp/install";
    let web_link = scheme == "https"
        && ["vscode.dev", "insiders.vscode.dev"].contains(&host)
        && link.path() == "/redirect/mcp/install";
    if app_link {
        let config =
            decode_component(link.query().unwrap_or_default()).and_then(|text| parse_json(&text));
        return Some(config.map_or_else(Vec::new, |config| config_drafts(&config, context, None)));
    }
    if web_link {
        let config = parse_json(param("config").unwrap_or_default());
        let inputs = param("inputs")
            .filter(|inputs| !inputs.is_empty())
            .unwrap_or("[]");
        let inputs = serde_json::from_str::<Value>(inputs).ok();
        return Some(match (config, inputs) {
            (Some(config), Some(inputs)) => {
                let mut whole = Map::from_iter([("inputs".to_owned(), inputs)]);
                whole.extend(config);
                config_drafts(&whole, context, name)
            }
            _ => Vec::new(),
        });
    }
    if scheme == "flecten" && host == "mcp" && link.path() == "/add" {
        return Some(match param("config") {
            Some(config) => decode_base64(config)
                .map_or_else(Vec::new, |config| config_drafts(&config, context, name)),
            None => {
                let source = ServerSource {
                    name: name.map(str::to_owned),
                    url: param("url").map(str::to_owned),
                    ..ServerSource::default()
                };
                one(source, context)
            }
        });
    }
    (scheme == "goose" && host == "extension").then(|| goose(&params, context))
}
