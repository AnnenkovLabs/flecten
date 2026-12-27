//! `atlas_edit_board`: create a board or change its title and columns.

use std::sync::Arc;

use fl_base::Result;
use fl_ports::Tool;
use fl_proto_services::atlas::{
    AtlasBoard, AtlasBoardMeta, AtlasColumn, AtlasColumnRole, AtlasKind, AtlasTree, LocalAtlasSpace,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{default_space, parsed, run};
use crate::app_tool::{fail, ok, tool};
use crate::host::AgentHost;

/// The columns a new board gets in the interface.
fn default_columns() -> Vec<AtlasColumn> {
    [
        ("backlog", "Backlog", AtlasColumnRole::Backlog),
        ("in-progress", "In Progress", AtlasColumnRole::Active),
        ("review", "Review", AtlasColumnRole::Review),
        ("done", "Done", AtlasColumnRole::Done),
    ]
    .into_iter()
    .map(|(id, title, role)| AtlasColumn {
        id: id.to_owned(),
        title: title.to_owned(),
        role,
    })
    .collect()
}

#[derive(Deserialize)]
struct Column {
    id: String,
    title: String,
    role: Option<AtlasColumnRole>,
}

#[derive(Deserialize)]
struct Edit {
    space: Option<LocalAtlasSpace>,
    path: String,
    title: Option<String>,
    columns: Option<Vec<Column>>,
}

async fn edit(
    host: Arc<AgentHost>,
    args: Edit,
    _: fl_ports::ToolContext,
) -> Result<fl_events::ToolResult> {
    let space = args.space.unwrap_or_else(default_space);
    let path = args.path.as_str();
    let reply = run(&host, "atlas.tree", json!({"space": space})).await?;
    let tree: AtlasTree = parsed("atlas.tree", reply)?;
    let exists = tree
        .entries
        .iter()
        .any(|entry| entry.path == path && entry.kind == AtlasKind::Board);
    let board: Option<AtlasBoard> = if exists {
        let reply = run(
            &host,
            "atlas.board.get",
            json!({"space": space, "path": path}),
        )
        .await?;
        Some(parsed("atlas.board.get", reply)?)
    } else {
        None
    };
    if board.is_none() && !path.starts_with("boards/") {
        return fail("A board lives at boards/<name>.");
    }
    let columns: Vec<AtlasColumn> = match args.columns {
        Some(columns) => columns
            .into_iter()
            .map(|next| {
                let old = board
                    .iter()
                    .flat_map(|board| &board.meta.columns)
                    .find(|old| old.id == next.id);
                AtlasColumn {
                    role: next.role.or(old.map(|old| old.role)).unwrap_or_default(),
                    id: next.id,
                    title: next.title,
                }
            })
            .collect(),
        None => board
            .as_ref()
            .map_or_else(default_columns, |board| board.meta.columns.clone()),
    };
    let kept = |id: &str| columns.iter().any(|column| column.id == id);
    let repeated = columns
        .iter()
        .enumerate()
        .any(|(at, column)| columns[..at].iter().any(|other| other.id == column.id));
    if repeated {
        return fail("Every column needs its own id.");
    }
    let stranded: Vec<_> = board
        .iter()
        .flat_map(|board| {
            board.cards.iter().filter(|card| {
                !kept(&card.status) && board.meta.columns.iter().any(|old| old.id == card.status)
            })
        })
        .map(|card| format!("{} \"{}\" ({})", card.id, card.title, card.status))
        .collect();
    if !stranded.is_empty() {
        return fail(format!(
            "These cards are in columns you left out: {}. Keep those columns, or first move the cards with the atlas card operation.",
            stranded.join(", ")
        ));
    }
    let slug = path.get("boards/".len()..).unwrap_or_default();
    let now = fl_base::time::now_iso();
    let old = board.as_ref().map(|board| &board.meta);
    let title = args
        .title
        .or_else(|| old.map(|meta| meta.name.clone()))
        .unwrap_or_else(|| slug.to_owned());
    let described: Vec<_> = columns
        .iter()
        .map(|column| format!("{} ({})", column.title, column.id))
        .collect();
    let meta = AtlasBoardMeta {
        id: old.map_or_else(|| slug.to_owned(), |meta| meta.id.clone()),
        name: title.clone(),
        icon: old
            .and_then(|meta| meta.icon.clone())
            .filter(|icon| !icon.is_empty()),
        columns,
        created_at: old.map_or_else(|| now.clone(), |meta| meta.created_at.clone()),
        updated_at: now,
        revision: old.and_then(|meta| meta.revision.clone()),
    };
    let saved: Value = json!({"space": space, "path": path, "board": meta});
    run(&host, "atlas.board.save", saved).await?;
    ok(format!(
        "{} board \"{title}\" at {path} with columns {}.",
        if board.is_some() {
            "Updated"
        } else {
            "Created"
        },
        described.join(", ")
    ))
}

pub(super) fn tool_of(host: &Arc<AgentHost>) -> Result<Arc<dyn Tool>> {
    Ok(
        tool(host, fl_base::schema!("tools/atlas_edit_board.json"), edit)?
            .writes()
            .shared(),
    )
}
