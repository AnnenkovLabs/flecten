//! The saved chats: search, usage, rename, fork, export, delete and the model of one.

mod history;
mod lookup;
mod manage;

use std::sync::Arc;

use fl_base::{Error, Result};
use fl_config::HarnessConfig;
use fl_events::Event;
use fl_events::storage::SessionSummary;
use fl_ports::Tool;
use serde_json::{Value, json};

use crate::host::AgentHost;

pub(crate) async fn chats(host: &AgentHost) -> Result<Vec<SessionSummary>> {
    host.read("sessions.list", Value::Null, "sessions").await
}

pub(crate) async fn events(host: &AgentHost, chat: &str) -> Result<Vec<Event>> {
    host.read("sessions.get", json!({"id": chat}), "events")
        .await
}

async fn config(host: &AgentHost) -> Result<HarnessConfig> {
    let mut reply = host.call("settings.get", Value::Null).await?;
    let config = reply
        .get_mut("settings")
        .and_then(|settings| settings.get_mut("config"))
        .map(Value::take)
        .unwrap_or_default();
    fl_base::json::from_value(config)
        .map_err(|error| Error::internal(format!("Flecten returned no settings: {error}")))
}

async fn existing(host: &AgentHost, id: &str) -> Result<SessionSummary> {
    chats(host)
        .await?
        .into_iter()
        .find(|chat| chat.id == id)
        .ok_or_else(|| {
            Error::invalid(format!(
                "There is no chat {id}. Find the id with chat_search."
            ))
        })
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    let mut tools = lookup::tools(host)?;
    tools.extend(manage::tools(host)?);
    Ok(tools)
}
