//! The commands of the window about MCP servers and skills.

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result, utf16};
use fl_ports::{CommandInput, CommandTable, Reply, reply};
use fl_proto::mcp::{McpAccess, McpDraft, McpEdit, McpHostApp};
use indexmap::IndexMap;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::runtime::ExtensionRuntime;
use crate::service::McpService;

/// The names of the commands, as the window sends them.
pub const EXTENSION_COMMANDS: [&str; 27] = [
    "mcp.status",
    "mcp.detect",
    "mcp.search",
    "mcp.found",
    "mcp.import",
    "mcp.add",
    "mcp.edit",
    "mcp.detail",
    "mcp.remove",
    "mcp.access",
    "mcp.reconnect",
    "mcp.oauth.start",
    "mcp.oauth.cancel",
    "mcp.oauth.signout",
    "mcp.app.open",
    "mcp.app.call",
    "mcp.app.read",
    "mcp.app.context",
    "mcp.elicitation.respond",
    "mcp.resource",
    "mcp.prompt",
    "skills.list",
    "skills.resource",
    "skills.reload",
    "skills.cards",
    "skills.cards.write",
    "skills.cards.cancel",
];

fn invalid(key: &str) -> Error {
    Error::invalid(format!("{key} is invalid"))
}

fn sized(value: &Value, key: &str, min: usize, max: usize) -> Result<String> {
    let text = value
        .as_str()
        .filter(|text| (min..=max).contains(&utf16::len(text)));
    text.map(str::to_owned).ok_or_else(|| invalid(key))
}

fn text(input: &CommandInput, key: &str, min: usize, max: usize) -> Result<String> {
    sized(input.get(key).unwrap_or(&Value::Null), key, min, max)
}

fn id(input: &CommandInput, key: &str) -> Result<String> {
    text(input, key, 1, 256)
}

fn ids(input: &CommandInput, key: &str, min: usize, max: usize) -> Result<Vec<String>> {
    let list = input
        .get(key)
        .and_then(Value::as_array)
        .filter(|list| (min..=max).contains(&list.len()));
    list.ok_or_else(|| invalid(key))?
        .iter()
        .map(|item| sized(item, key, 1, 256))
        .collect()
}

/// An object of texts; absent is empty.
fn record(input: &CommandInput, key: &str, key_max: usize) -> Result<IndexMap<String, String>> {
    let Some(value) = input.get(key) else {
        return Ok(IndexMap::new());
    };
    let object = value.as_object().ok_or_else(|| invalid(key))?;
    object
        .iter()
        .map(|(name, value)| {
            if !(1..=key_max).contains(&utf16::len(name)) {
                return Err(invalid(key));
            }
            Ok((name.clone(), sized(value, key, 0, 8192)?))
        })
        .collect()
}

fn word<T: DeserializeOwned>(input: &CommandInput, key: &str) -> Result<T> {
    let value = input.get(key).cloned().unwrap_or_default();
    fl_base::json::from_value(value).map_err(|_| invalid(key))
}

async fn detect(service: &McpService, input: &CommandInput) -> Result<Vec<McpDraft>> {
    match text(input, "path", 1, 4096) {
        Ok(path) => service.detect_file(&path).await,
        Err(_) => Ok(service.detect_text(&text(input, "text", 0, 200_000)?)),
    }
}

async fn answer(runtime: ExtensionRuntime, input: CommandInput) -> Result<Reply> {
    let service = McpService::new(runtime.clone());
    let value = match input.kind() {
        "mcp.status" => json!({ "mcp": service.status().await? }),
        "mcp.detect" => json!({ "mcpDrafts": detect(&service, &input).await? }),
        "mcp.search" => {
            json!({ "mcpCatalog": service.search(&text(&input, "query", 0, 256)?).await })
        }
        "mcp.found" => json!({ "mcpFound": service.found().await? }),
        "mcp.import" => {
            let app: McpHostApp = word(&input, "app")?;
            let (saved, drafts) = service.import(app, &ids(&input, "ids", 0, 64)?).await?;
            json!({ "mcp": service.status().await?, "ids": saved, "mcpDrafts": drafts })
        }
        "mcp.add" => {
            let draft = McpDraft::parse(input.get("draft").cloned().unwrap_or_default());
            let draft = draft.map_err(|issue| Error::invalid(issue.to_string()))?;
            let added = service.add(draft, record(&input, "values", 256)?).await?;
            json!({ "mcp": service.status().await?, "id": added })
        }
        "mcp.edit" => {
            let server = id(&input, "id")?;
            let edit = McpEdit::parse(input.get("edit").cloned().unwrap_or_default());
            let edit = edit.map_err(|issue| Error::invalid(issue.to_string()))?;
            json!({ "mcp": service.edit(&server, edit).await? })
        }
        "mcp.detail" => json!({ "mcpDetail": service.detail(&id(&input, "id")?)? }),
        "mcp.remove" => json!({ "mcp": service.remove(&id(&input, "id")?).await? }),
        "mcp.access" => {
            let server = id(&input, "id")?;
            let tools = ids(&input, "tools", 1, 2000)?;
            let access: McpAccess = word(&input, "access")?;
            json!({ "mcp": service.access(&server, tools, access).await? })
        }
        "mcp.reconnect" => {
            let server = input.get("id").map(|_| id(&input, "id")).transpose()?;
            json!({ "mcp": service.reconnect(server.as_deref()).await? })
        }
        "mcp.oauth.start" => {
            json!({ "authorization": service.start_sign_in(&id(&input, "id")?).await? })
        }
        "mcp.oauth.cancel" => {
            service.cancel_sign_in(&id(&input, "id")?);
            json!({})
        }
        "mcp.oauth.signout" => json!({ "mcp": service.sign_out(&id(&input, "id")?).await? }),
        "mcp.app.open" => {
            let (server, uri) = (id(&input, "server")?, text(&input, "uri", 1, 4096)?);
            json!({ "mcpApp": service.open_widget(&server, &uri).await? })
        }
        "mcp.app.call" => {
            let (server, tool) = (id(&input, "server")?, id(&input, "tool")?);
            let args = input.get("args").filter(|args| !args.is_null()).cloned();
            let args = args.unwrap_or_else(|| Value::Object(JsonObject::new()));
            json!({ "mcpResult": service.call_widget_tool(&server, &tool, args).await? })
        }
        "mcp.app.read" => {
            let (server, uri) = (id(&input, "server")?, text(&input, "uri", 1, 4096)?);
            json!({ "mcpResource": service.read_widget_resource(&server, &uri).await? })
        }
        "mcp.app.context" => {
            let (session, call) = (id(&input, "sessionId")?, id(&input, "callId")?);
            let (server, shown) = (id(&input, "server")?, text(&input, "text", 0, 200_000)?);
            runtime.contexts().set(&session, &call, &server, &shown);
            json!({})
        }
        "mcp.elicitation.respond" => {
            let request = id(&input, "id")?;
            let response = input.get("response").cloned().unwrap_or_default();
            json!({ "answered": runtime.elicitation().answer(&request, response)? })
        }
        "mcp.resource" => {
            let (server, uri) = (id(&input, "server")?, text(&input, "uri", 1, 4096)?);
            json!({ "attachedContext": runtime.resource(&server, &uri).await? })
        }
        "mcp.prompt" => {
            let (server, name) = (id(&input, "server")?, id(&input, "name")?);
            let args = record(&input, "args", 128)?;
            let args = args
                .into_iter()
                .map(|(key, value)| (key, Value::String(value)))
                .collect();
            json!({ "attachedContext": runtime.prompt(&server, &name, args).await? })
        }
        "skills.resource" => {
            let (name, path) = (id(&input, "name")?, text(&input, "path", 1, 4096)?);
            json!({ "resource": runtime.skill_resource(&name, &path).await? })
        }
        "skills.list" => json!({ "skills": runtime.skills()? }),
        "skills.reload" => json!({ "skills": runtime.app()?.reload_skills().await? }),
        "skills.cards" => json!({ "skillCards": runtime.app()?.skill_cards().snapshot().await? }),
        "skills.cards.write" => {
            let all = input.flag("all")?;
            let model = input.get("model").cloned().unwrap_or_default();
            let cards = runtime.app()?.skill_cards();
            json!({ "skillCards": cards.write(model, all).await? })
        }
        "skills.cards.cancel" => {
            json!({ "skillCards": runtime.app()?.skill_cards().cancel().await? })
        }
        other => return Err(Error::invalid(format!("unknown command: {other}"))),
    };
    reply(value)
}

/// Every command of this crate, answered by `runtime`.
pub fn commands(runtime: &ExtensionRuntime) -> CommandTable {
    let mut table = CommandTable::new();
    for name in EXTENSION_COMMANDS {
        let runtime = runtime.clone();
        let handler = move |input: CommandInput| -> BoxFuture<'static, Result<Reply>> {
            Box::pin(answer(runtime.clone(), input))
        };
        table.on(name, Arc::new(handler));
    }
    table
}
