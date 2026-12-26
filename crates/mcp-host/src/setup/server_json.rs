//! `server.json` of the registry (2025-12-11).

use std::collections::{HashMap, HashSet};

use fl_base::strings::encode_uri_component;
use fl_base::utf16;
use fl_mcp::mcp_site_icon;
use fl_proto::mcp::{McpDraft, McpDraftServer, McpField, McpFieldFormat};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

use super::draft::{add_field, braced, draft_id, finish_draft, substitute, token_of};
use super::server_schema::{Argument, Icon, Input, Package, Remote, Server, Templated};
use super::source::Which;

const GITHUB: &str = "io.github.";

type Fields = IndexMap<String, McpField>;

fn runner_of(registry_type: &str) -> Option<&'static str> {
    match registry_type {
        "npm" => Some("npx"),
        "pypi" => Some("uvx"),
        "oci" => Some("docker"),
        "nuget" => Some("dnx"),
        _ => None,
    }
}

fn cut(text: &str, units: usize) -> String {
    utf16::head(text, units).to_owned()
}

fn input_field(key: &str, input: &Input) -> McpField {
    McpField {
        key: cut(key, 256),
        label: cut(key, 256),
        description: input.description.as_deref().map(|text| cut(text, 2000)),
        required: input.is_required.unwrap_or_default(),
        secret: input.is_secret.unwrap_or_default(),
        format: match input.format.as_deref() {
            Some("number") => McpFieldFormat::Number,
            Some("boolean") => McpFieldFormat::Boolean,
            Some("filepath") => McpFieldFormat::File,
            _ => McpFieldFormat::String,
        },
        value: input.default.clone(),
        placeholder: input.placeholder.clone(),
        choices: input.choices.clone(),
    }
}

fn is_variable(name: &str) -> bool {
    !name.is_empty() && !name.contains(['"', '\'', ' ', '{', ':', ','])
}

/// The template of an input: fixed text, text with variables, or one field of its own.
fn template(
    key: &str,
    input: &Input,
    variables: Option<&HashMap<String, Input>>,
    fields: &mut Fields,
) -> String {
    let Some(value) = &input.value else {
        return token_of(&add_field(fields, input_field(key, input)));
    };
    let mut names = braced(value, "{");
    let mut seen = HashSet::new();
    names.retain(|name| is_variable(name) && seen.insert(*name));
    let inherited = Input {
        description: input.description.clone(),
        is_required: input.is_required,
        is_secret: input.is_secret,
        ..Input::default()
    };
    let mut pairs = Vec::new();
    for name in names {
        let variable = variables
            .and_then(|all| all.get(name))
            .unwrap_or(&inherited);
        let token = match &variable.value {
            Some(fixed) => fixed.clone(),
            None => token_of(&add_field(fields, input_field(name, variable))),
        };
        // Some publishers write `${name}` where the format says `{name}`.
        pairs.push((format!("${{{name}}}"), token.clone()));
        pairs.push((format!("{{{name}}}"), token));
    }
    substitute(value, &pairs)
}

fn templated(key: &str, value: &Templated, fields: &mut Fields) -> String {
    template(key, &value.input, value.variables.as_ref(), fields)
}

fn argument(entry: &Argument, fields: &mut Fields) -> Vec<String> {
    match entry {
        Argument::Positional { value_hint, value } => {
            vec![templated(
                value_hint.as_deref().unwrap_or("argument"),
                value,
                fields,
            )]
        }
        Argument::Named { name, value } if value.input.value.as_deref() == Some("") => {
            vec![name.clone()]
        }
        Argument::Named { name, value } => {
            let bare = name.trim_start_matches('-');
            let key = if bare.is_empty() { "argument" } else { bare };
            vec![name.clone(), templated(key, value, fields)]
        }
    }
}

fn local_server(entry: &Package, fields: &mut Fields) -> McpDraftServer {
    let fallback = runner_of(&entry.registry_type).unwrap_or_default();
    let hint = entry.runtime_hint.as_deref().unwrap_or_default();
    let runner = if ["npx", "bunx", "uvx", "docker", "dnx"].contains(&hint) {
        hint
    } else {
        fallback
    };
    let prefix: &[&str] = match runner {
        "npx" => &["-y"],
        "docker" => &["run", "-i", "--rm"],
        _ => &[],
    };
    let mut env = IndexMap::new();
    for variable in entry.environment_variables.iter().flatten() {
        env.insert(
            variable.name.clone(),
            templated(&variable.name, &variable.value, fields),
        );
    }
    let mut args: Vec<String> = prefix.iter().map(|&word| word.to_owned()).collect();
    for arg in entry.runtime_arguments.iter().flatten() {
        let word = match arg {
            Argument::Named { name, .. } => name.as_str(),
            Argument::Positional { value, .. } => value.input.value.as_deref().unwrap_or_default(),
        };
        if !prefix.contains(&word) {
            args.extend(argument(arg, fields));
        }
    }
    let own: Vec<String> = entry
        .package_arguments
        .iter()
        .flatten()
        .flat_map(|arg| argument(arg, fields))
        .collect();
    if runner == "docker" {
        args.extend(env.keys().flat_map(|name| ["-e".to_owned(), name.clone()]));
    }
    args.push(
        match entry
            .version
            .as_deref()
            .filter(|version| !version.is_empty())
        {
            Some(version) if entry.registry_type != "oci" => {
                format!("{}@{version}", entry.identifier)
            }
            _ => entry.identifier.clone(),
        },
    );
    if runner == "dnx" {
        args.push("--yes".into());
        if !own.is_empty() {
            args.push("--".into());
        }
    }
    args.extend(own);
    McpDraftServer::Local {
        command: runner.to_owned(),
        args,
        env,
        cwd: None,
    }
}

fn remote_server(remote: &Remote, address: &str, fields: &mut Fields) -> McpDraftServer {
    let input = Input {
        value: Some(address.to_owned()),
        is_required: Some(true),
        ..Input::default()
    };
    let url = template("url", &input, remote.variables.as_ref(), fields);
    let mut headers = IndexMap::new();
    for header in remote.headers.iter().flatten() {
        headers.insert(
            header.name.clone(),
            templated(&header.name, &header.value, fields),
        );
    }
    McpDraftServer::Remote { url, headers }
}

/// The draft of one `server.json`. Invalid or unrunnable entries give none.
pub fn registry_drafts(server: &Value, which: Which<'_>) -> Vec<McpDraft> {
    let Ok(server) = Server::deserialize(server) else {
        return Vec::new();
    };
    if !server.valid() {
        return Vec::new();
    }
    let name = server.name.as_str();
    let slash = name.find('/').filter(|&slash| slash > 0);
    let namespace = slash.map_or("", |slash| &name[..slash]);
    let icons = Vec::<Icon>::deserialize(&server.icons)
        .ok()
        .filter(|icons| icons.iter().all(|icon| utf16::len(&icon.src) <= 2048))
        .unwrap_or_default();
    // The registry proves who owns a name: a GitHub account or a domain written backwards.
    let picture = icons
        .into_iter()
        .map(|icon| icon.src)
        .find(|src| src.starts_with("https://"))
        .or_else(|| match namespace.strip_prefix(GITHUB) {
            Some(account) => Some(format!(
                "https://avatars.githubusercontent.com/{}?s=80",
                encode_uri_component(account)
            )),
            None => {
                let domain: Vec<&str> = namespace.split('.').rev().collect();
                mcp_site_icon(&format!("https://{}", domain.join(".")))
            }
        });
    let remote = ["streamable-http", "sse"].iter().find_map(|kind| {
        server
            .remotes
            .iter()
            .filter(|remote| remote.kind == *kind)
            .find_map(|remote| {
                let url = remote.url.as_deref()?;
                (url.starts_with("http://") || url.starts_with("https://")).then_some((remote, url))
            })
    });
    let local = server.packages.iter().find(|package| {
        runner_of(&package.registry_type).is_some()
            && package
                .transport
                .as_ref()
                .is_none_or(|transport| transport.kind == "stdio")
    });
    let mut fields = Fields::new();
    let launch = match (remote, local) {
        (Some((remote, url)), _) => remote_server(remote, url, &mut fields),
        (None, Some(package)) => local_server(package, &mut fields),
        (None, None) => return Vec::new(),
    };
    let after = &name[slash.map_or(0, |slash| slash + 1)..];
    let title = server.title.as_deref().filter(|title| !title.is_empty());
    let shown = cut(
        title.unwrap_or(if after.is_empty() { name } else { after }),
        256,
    );
    let filled = |text: &Option<String>, units| {
        text.as_deref()
            .filter(|t| !t.is_empty())
            .map(|t| cut(t, units))
    };
    let draft = McpDraft {
        id: draft_id(&shown, &HashSet::new()),
        name: shown,
        description: filled(&server.description, 2000),
        website: filled(&server.website_url, 2048),
        publisher: slash.map(|_| cut(namespace, 256)),
        icon_source: picture,
        icon: None,
        server: launch,
        fields: fields.into_values().collect(),
        missing: None,
        added: None,
    };
    finish_draft(draft, which).into_iter().collect()
}
