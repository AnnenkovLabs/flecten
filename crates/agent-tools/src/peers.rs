//! Messaging between chats that work side by side, and which chat changed a file.

mod who;

use std::sync::Arc;

use fl_base::{Error, Result};
use fl_ports::{Peers, Tool};
use serde::Deserialize;

use crate::app_tool::tool;
use crate::host::AgentHost;

fn peers_of(host: &AgentHost, unavailable: &str) -> Result<Arc<dyn Peers>> {
    host.peers().ok_or_else(|| Error::invalid(unavailable))
}

const NO_PEERS: &str = "Other chats are unavailable in this runtime.";

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    chat_id: String,
    message: String,
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(
            host,
            fl_base::schema!("tools/chats_working_nearby.json"),
            |host, _: Nothing, context| async move {
                let peers = peers_of(&host, NO_PEERS)?;
                Ok(peers
                    .list(context.owner_session(), context.signal.clone())
                    .await)
            },
        )?
        .reads()
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/message_another_chat.json"),
            |host, args: Message, context| async move {
                let peers = peers_of(&host, NO_PEERS)?;
                Ok(peers
                    .send(context.owner_session(), &args.chat_id, &args.message)
                    .await)
            },
        )?
        .trim(&["message"])
        .shared(),
        who::tool(host)?,
    ])
}
