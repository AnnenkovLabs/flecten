//! The `mcp add` commands of other programs.

use fl_proto::mcp::McpDraft;
use indexmap::IndexMap;

use super::config_json::{config_drafts, parse_json};
use super::name::base_name;
use super::source::{DraftContext, ServerSource, server_draft};

/// Options of the `mcp add` commands that take a value.
const VALUE_OPTIONS: &str = "-s --scope -t --transport -e --env -H --header --url \
    --bearer-token-env-var --client-id --callback-port --timeout --description --include-tools \
    --exclude-tools";
const FLAGS: [&str; 2] = ["--client-secret", "--trust"];

pub(crate) fn is_http_url(value: &str) -> bool {
    value.starts_with("http://") || value.starts_with("https://")
}

#[derive(Default)]
struct AddLine {
    positionals: Vec<String>,
    env: IndexMap<String, String>,
    headers: IndexMap<String, String>,
    transport: Option<String>,
    url: Option<String>,
    bearer: Option<String>,
}

fn read_add(words: &[String]) -> Option<AddLine> {
    let mut line = AddLine::default();
    let mut literal = false;
    let mut words = words.iter();
    while let Some(word) = words.next() {
        // After the program of a local server every word is its own argument.
        let options = line.positionals.len() < 2 || is_http_url(&line.positionals[1]);
        if literal || !options || !word.starts_with('-') {
            line.positionals.push(word.clone());
            continue;
        }
        if word == "--" {
            literal = true;
            continue;
        }
        let split = word
            .starts_with("--")
            .then(|| word.split_once('='))
            .flatten();
        let flag = split.map_or(word.as_str(), |(flag, _)| flag);
        if FLAGS.contains(&flag) {
            continue;
        }
        if !VALUE_OPTIONS
            .split_whitespace()
            .any(|option| option == flag)
        {
            return None;
        }
        let value = match split {
            Some((_, value)) => value.to_owned(),
            None => words.next()?.clone(),
        };
        match flag {
            "-e" | "--env" => {
                let (key, rest) = value.split_once('=').unwrap_or((&value, ""));
                line.env.insert(key.to_owned(), rest.to_owned());
            }
            "-H" | "--header" => {
                let (key, rest) = value.split_once(':').unwrap_or((&value, ""));
                let trim = fl_base::strings::trim;
                line.headers
                    .insert(trim(key).to_owned(), trim(rest).to_owned());
            }
            "-t" | "--transport" => line.transport = Some(value),
            "--url" => line.url = Some(value),
            "--bearer-token-env-var" => line.bearer = Some(value),
            _ => {}
        }
    }
    Some(line)
}

/// Drafts of a command that adds a server elsewhere, or nothing for any other command.
pub(crate) fn adder_drafts(
    words: &[String],
    context: &mut DraftContext<'_>,
) -> Option<Vec<McpDraft>> {
    let word = |index: usize| words.get(index).map(String::as_str).unwrap_or_default();
    let program = base_name(word(0));
    if (program == "code" || program == "code-insiders") && word(1) == "--add-mcp" {
        let config = parse_json(word(2));
        return Some(config.map_or_else(Vec::new, |config| config_drafts(&config, context, None)));
    }
    if !["claude", "codex", "gemini"].contains(&program) || word(1) != "mcp" {
        return None;
    }
    let rest = words.get(3..).unwrap_or_default();
    if program == "claude" && word(2) == "add-json" {
        let line = read_add(rest).unwrap_or_default();
        let config = line.positionals.get(1).and_then(|json| parse_json(json));
        return Some(config.map_or_else(Vec::new, |mut config| {
            config.insert("name".into(), line.positionals[0].clone().into());
            config_drafts(&config, context, None)
        }));
    }
    if word(2) != "add" {
        return None;
    }
    let Some(mut line) = read_add(rest) else {
        return Some(Vec::new());
    };
    let name = line.positionals.first().cloned();
    let target = line.positionals.get(1..).unwrap_or_default();
    let url = line.url.clone().or_else(|| target.first().cloned());
    let remote = line.url.is_some()
        || match line.transport.as_deref() {
            None => is_http_url(url.as_deref().unwrap_or_default()),
            Some(transport) => transport != "stdio",
        };
    if let Some(bearer) = line.bearer.as_ref().filter(|bearer| !bearer.is_empty()) {
        line.headers
            .insert("Authorization".into(), format!("Bearer ${{{bearer}}}"));
    }
    let source = if remote {
        ServerSource {
            name,
            url,
            headers: line.headers,
            ..ServerSource::default()
        }
    } else {
        ServerSource {
            name,
            command: target.first().cloned(),
            args: target.get(1..).unwrap_or_default().to_vec(),
            env: line.env,
            ..ServerSource::default()
        }
    };
    Some(server_draft(source, context).into_iter().collect())
}
