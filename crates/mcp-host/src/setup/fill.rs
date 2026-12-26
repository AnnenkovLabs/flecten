//! Turns a draft and the values of the person into a server of the settings.

use fl_base::strings::encode_uri_component;
use fl_base::{Error, Result};
use fl_proto::mcp::{McpDraft, McpDraftServer};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use super::draft::{expand_home, substitute, token_of};

struct Resolved {
    token: String,
    value: String,
    secret: bool,
}

/// The server with its values in place, as JSON of the settings; secret names are listed.
pub fn fill_draft(draft: &McpDraft, values: &IndexMap<String, String>) -> Result<Value> {
    let resolved = draft
        .fields
        .iter()
        .map(|field| {
            let value = values
                .get(&field.key)
                .or(field.value.as_ref())
                .cloned()
                .unwrap_or_default();
            if value.is_empty() && field.required {
                return Err(Error::invalid(format!("Missing value: {}", field.label)));
            }
            Ok(Resolved {
                token: token_of(&field.key),
                value,
                secret: field.secret,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let pairs: Vec<(String, String)> = resolved
        .iter()
        .map(|r| (r.token.clone(), r.value.clone()))
        .collect();
    let dropped = |text: &str| {
        resolved
            .iter()
            .any(|r| r.value.is_empty() && text.contains(&r.token))
    };
    let fill = |text: &str| substitute(text, &pairs);
    let mut secrets = Vec::new();
    let mut record = |source: &IndexMap<String, String>| {
        let mut out = Map::new();
        for (name, template) in source.iter().filter(|(_, template)| !dropped(template)) {
            if resolved
                .iter()
                .any(|r| r.secret && template.contains(&r.token))
            {
                secrets.push(name.clone());
            }
            out.insert(name.clone(), fill(template).into());
        }
        Value::Object(out)
    };
    let mut server = match &draft.server {
        McpDraftServer::Remote { url, headers } => {
            let encoded: Vec<(String, String)> = resolved
                .iter()
                .map(|r| (r.token.clone(), encode_uri_component(&r.value)))
                .collect();
            // A value that starts the address is the origin itself and stays as written.
            let address = match resolved.iter().find(|r| url.starts_with(&r.token)) {
                Some(head) => format!(
                    "{}{}",
                    head.value,
                    substitute(&url[head.token.len()..], &encoded)
                ),
                None => substitute(url, &encoded),
            };
            json!({ "url": address, "headers": record(headers) })
        }
        McpDraftServer::Local {
            command,
            args,
            env,
            cwd,
        } => {
            let mut filled = Vec::new();
            for (index, arg) in args.iter().enumerate() {
                if dropped(arg) {
                    continue;
                }
                // shortcut: a flag is taken as the name of the next argument; needs argument metadata in the draft to be exact.
                let names = args.get(index + 1).is_some_and(|next| {
                    dropped(next)
                        && !next.starts_with('-')
                        && arg.starts_with('-')
                        && !arg.contains('=')
                        && !arg.contains("${")
                });
                if !names {
                    filled.push(expand_home(&fill(arg)));
                }
            }
            let mut server = json!({
                "command": expand_home(&fill(command)),
                "args": filled,
                "env": record(env),
                "protocol": "auto",
            });
            if let Some(cwd) = cwd
                .as_deref()
                .filter(|cwd| !cwd.is_empty() && !dropped(cwd))
            {
                server["cwd"] = expand_home(&fill(cwd)).into();
            }
            server
        }
    };
    server["enabled"] = true.into();
    server["timeoutMs"] = 60_000.into();
    server["name"] = draft.name.clone().into();
    let optional = [
        ("website", &draft.website),
        ("icon", &draft.icon_source),
        ("description", &draft.description),
    ];
    for (key, value) in optional {
        if let Some(value) = value.as_deref().filter(|value| !value.is_empty()) {
            server[key] = value.into();
        }
    }
    if !secrets.is_empty() {
        server["secrets"] = secrets.into();
    }
    Ok(server)
}
