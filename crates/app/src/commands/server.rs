//! The link to a server and what is done on it.

use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use fl_proto_services::server::{ServerLinkState, ServerState};
use serde_json::{Value, json};

use super::{Commands, read};
use crate::ports::server_link::{ServerLink, plain};

async fn link(method: &'static str, path: &str, body: Option<Value>) -> Result<Value> {
    let state = ServerLink::of_process().daemon(method, path, body).await?;
    Ok(json!({ "state": read::<ServerLinkState>(state)? }))
}

async fn forward(command: Value) -> Result<Value> {
    let command: JsonObject = fl_base::json::from_value(command)?;
    ServerLink::of_process().at_server(plain(command)).await
}

fn part(answer: &Value, key: &str) -> Result<Value> {
    let part = answer.get(key).cloned();
    part.ok_or_else(|| Error::internal(format!("The server gave no {key}.")))
}

pub(super) fn add(commands: &mut Commands) {
    commands.on("link.state", |_, _| link("GET", "/v1/link", None));
    commands.on("link.disconnect", |_, _| link("DELETE", "/v1/link", None));
    commands.on("link.migrate", |_, _| {
        link("POST", "/v1/link/migrate", Some(json!({})))
    });
    commands.on("link.connect", |_, input| async move {
        let body = json!({ "url": input.required("url")?, "code": input.required("code")? });
        link("POST", "/v1/link", Some(body)).await
    });
    commands.on("link.share", |_, input| async move {
        let body = json!({ "paths": input.strings("paths") });
        link("PUT", "/v1/link/shared", Some(body)).await
    });
    commands.on("server.state", |_, input| async move {
        let state: ServerState = read(forward(input.into_value()).await?)?;
        Ok(json!({ "state": state }))
    });
    commands.on("server.clone", |_, input| async move {
        let answer = forward(input.into_value()).await?;
        Ok(json!({ "project": part(&answer, "project")? }))
    });
    commands.on("server.remove", |_, input| async move {
        forward(input.into_value()).await?;
        Ok(json!({}))
    });
    commands.on("server.providers.copy", |rt, input| async move {
        let providers = rt.app.export_providers(&input.strings("providers"))?;
        let command = json!({ "type": "server.providers.copy", "providers": providers });
        let answer = forward(command).await?;
        let copied: Vec<String> = read(part(&answer, "providers")?)?;
        Ok(json!({ "providers": copied }))
    });
}
