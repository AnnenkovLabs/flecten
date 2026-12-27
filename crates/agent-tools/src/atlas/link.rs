//! `atlas_link_chat`: name a chat in a page, as a proposal when the page is the person's.

use std::path::Path;
use std::sync::Arc;

use fl_atlas::{
    Atlas, DocumentKind, PageEdits, WriteResult, checked_path, document_kind, file_page, write_page,
};
use fl_base::{Error, Result};
use fl_events::ToolResult;
use fl_ports::{Tool, ToolContext};
use fl_proto_services::atlas::{AtlasAuthor, AtlasDocument, LocalAtlasSpace};
use indexmap::IndexSet;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{default_space, explain, parsed, run};
use crate::app_tool::{fail, ok, tool};
use crate::host::AgentHost;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    space: Option<LocalAtlasSpace>,
    path: String,
    chat_id: Option<String>,
}

async fn link(host: Arc<AgentHost>, args: Link, context: ToolContext) -> Result<ToolResult> {
    let space = args.space.unwrap_or_else(default_space);
    let caller = context.owner_session();
    let session = args.chat_id.as_deref().unwrap_or(caller);
    let path = args.path.as_str();
    if !matches!(document_kind(path), Ok(DocumentKind::Page)) {
        return match document_kind(path) {
            Ok(_) => fail("Only a page can link to a chat."),
            Err(error) => Err(explain(error)),
        };
    }
    let reply = run(&host, "atlas.read", json!({"space": space, "path": path})).await?;
    let document: AtlasDocument = parsed("atlas.read", reply)?;
    let settings = run(&host, "settings.get", Value::Null).await?;
    let info = &settings["settings"]["info"];
    let cwd = info["cwd"]
        .as_str()
        .ok_or_else(|| Error::internal("Flecten returned no settings."))?;
    let atlas = Atlas::new(Path::new(cwd), info["projectRoot"].as_str().map(Path::new))?;
    let target = atlas.space(Some(space)).map_err(explain)?;
    let file = checked_path(target.root(), Some(path)).map_err(explain)?;
    let meta = file_page(path, &file, &document.text)?.meta;
    if meta.author != AtlasAuthor::User {
        let fields = json!({"space": space, "path": path, "sessionId": session});
        run(&host, "atlas.link", fields).await?;
        return ok(format!("Linked chat {session} to {path}."));
    }
    // The page is the person's own, so the link waits for their review like any other edit.
    let mut sessions: IndexSet<String> = meta
        .sessions
        .clone()
        .unwrap_or_default()
        .into_iter()
        .collect();
    sessions.insert(session.to_owned());
    let sessions: Vec<_> = sessions.into_iter().collect();
    let edits = PageEdits {
        sessions: Some(&sessions),
        ..PageEdits::default()
    };
    let next = write_page(path, &document.text, AtlasAuthor::User, Some(&meta), edits)?;
    let summary = format!("Link chat {session} to this page");
    // The new text was made from what was just read.
    target.saw(caller, path, &document.revision);
    let written = target
        .agent_write(path, &next, caller, &summary, &context.signal)
        .await
        .map_err(explain)?;
    let proposal = match written {
        WriteResult::Proposed(proposal) => proposal.id,
        WriteResult::Saved { .. } => return ok(format!("Linked chat {session} to {path}.")),
    };
    ok(format!(
        "The user wrote {path}, so the link waits as proposal {proposal} until they accept it in Atlas."
    ))
}

pub(super) fn tool_of(host: &Arc<AgentHost>) -> Result<Arc<dyn Tool>> {
    Ok(
        tool(host, fl_base::schema!("tools/atlas_link_chat.json"), link)?
            .writes()
            .shared(),
    )
}
