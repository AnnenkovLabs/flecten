//! Atlas work beyond reading and writing pages: moving, trash, links, boards and reviews.

mod board;
mod link;

use std::sync::Arc;

use fl_atlas::atlas_code;
use fl_base::{Error, Result};
use fl_events::tool::UntrustedSource;
use fl_ports::{CommandBus, Tool, ToolRisk};
use fl_proto_services::atlas::{AtlasProposal, AtlasTrashItem, AtlasUnfinished, LocalAtlasSpace};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::app_tool::{fail, ok, text, tool};
use crate::host::AgentHost;

const NOT_FOUND: &str = "Atlas has nothing at that path or id. List the spaces with the atlas tool, or atlas_list_trash for deleted items.";

/// What the model can do about a refusal of Atlas.
fn explain(error: Error) -> Error {
    let message = match atlas_code(&error) {
        Some("not_found") => NOT_FOUND,
        Some("exists") => "Something already has that name. Choose another path.",
        Some("invalid_path") => {
            "That path does not fit. Paths are relative to the space root, pages end in .md, canvases in .canvas, boards are boards/<name>."
        }
        Some("conflict") => "It changed meanwhile. Read it again and retry.",
        _ => return error,
    };
    Error::new(error.code, message)
}

async fn run(host: &AgentHost, command: &str, args: Value) -> Result<Value> {
    let fields = match args {
        Value::Object(fields) => fields,
        _ => Default::default(),
    };
    let reply = host.command(command, fields).await.map_err(explain)?;
    Ok(reply.map_or(Value::Null, Value::Object))
}

fn parsed<T: DeserializeOwned>(command: &str, value: Value) -> Result<T> {
    fl_base::json::from_value(value).map_err(|error| Error::internal(format!("{command}: {error}")))
}

async fn list<T: DeserializeOwned>(
    host: &AgentHost,
    command: &str,
    args: Value,
    field: &str,
) -> Result<Vec<T>> {
    let mut reply = run(host, command, args).await?;
    parsed(command, reply[field].take())
}

fn default_space() -> LocalAtlasSpace {
    if fl_base::env::product("PROJECTLESS").as_deref() == Some("1") {
        LocalAtlasSpace::Personal
    } else {
        LocalAtlasSpace::Project
    }
}

fn spaces() -> &'static [LocalAtlasSpace] {
    match default_space() {
        LocalAtlasSpace::Project => &[LocalAtlasSpace::Project, LocalAtlasSpace::Personal],
        LocalAtlasSpace::Personal => &[LocalAtlasSpace::Personal],
    }
}

async fn trashed(host: &AgentHost, space: LocalAtlasSpace) -> Result<Vec<AtlasTrashItem>> {
    list(host, "atlas.trash.list", json!({"space": space}), "items").await
}

fn moved_to_trash(what: &str, reply: &Value) -> String {
    let id = reply["id"].as_str().unwrap_or("undefined");
    format!("Moved {what} to the Atlas trash with id {id}. atlas_restore brings it back.")
}

#[derive(Deserialize)]
struct Move {
    space: Option<LocalAtlasSpace>,
    from: String,
    to: String,
}

#[derive(Deserialize)]
struct Delete {
    space: Option<LocalAtlasSpace>,
    path: String,
}

#[derive(Deserialize)]
struct Restore {
    id: String,
}

#[derive(Deserialize)]
struct CardDelete {
    space: Option<LocalAtlasSpace>,
    board: String,
    id: String,
}

#[derive(Deserialize)]
struct Nothing {}

fn space_named(args: &Value) -> String {
    let named = args["space"].as_str();
    named.unwrap_or(default_space().as_str()).to_owned()
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(
            host,
            fl_base::schema!("tools/atlas_move.json"),
            |host, args: Move, _| async move {
                let space = args.space.unwrap_or_else(default_space);
                let fields = json!({"space": space, "from": args.from, "to": args.to});
                run(&host, "atlas.move", fields).await?;
                ok(format!(
                    "Moved {} to {}. Wiki links that named it now point there.",
                    args.from, args.to
                ))
            },
        )?
        .writes()
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/atlas_delete.json"),
            |host, args: Delete, _| async move {
                let space = args.space.unwrap_or_else(default_space);
                let fields = json!({"space": space, "path": args.path});
                let reply = run(&host, "atlas.delete", fields).await?;
                ok(moved_to_trash(&args.path, &reply))
            },
        )?
        .writes()
        .risky(|args| {
            Some(ToolRisk {
                label: "Delete from Atlas".to_owned(),
                detail: format!(
                    "{}: {} moves to the Atlas trash.",
                    space_named(args),
                    text(args, "path")
                ),
            })
        })
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/atlas_list_trash.json"),
            |host, _: Nothing, _| async move {
                let mut lines = Vec::new();
                for space in spaces() {
                    for item in trashed(&host, *space).await? {
                        lines.push(format!(
                            "- id: {}, space: {}, {} \"{}\", path: {}, deleted: {}",
                            item.id,
                            space.as_str(),
                            item.kind.as_str(),
                            item.title,
                            item.path,
                            item.deleted_at
                        ));
                    }
                }
                if lines.is_empty() {
                    return ok("The Atlas trash is empty.");
                }
                ok(lines.join("\n"))
            },
        )?
        .reads()
        .from(UntrustedSource::File, "Atlas")
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/atlas_restore.json"),
            |host, args: Restore, _| async move {
                for space in spaces() {
                    let items = trashed(&host, *space).await?;
                    if !items.iter().any(|item| item.id == args.id) {
                        continue;
                    }
                    let fields = json!({"space": space, "id": args.id});
                    let reply = run(&host, "atlas.trash.restore", fields).await?;
                    return ok(format!(
                        "Restored to {} in the {} space.",
                        reply["path"].as_str().unwrap_or("undefined"),
                        space.as_str()
                    ));
                }
                fail("No deleted item has that id. Call atlas_list_trash for the ids.")
            },
        )?
        .writes()
        .shared(),
        link::tool_of(host)?,
        board::tool_of(host)?,
        tool(
            host,
            fl_base::schema!("tools/atlas_card_delete.json"),
            |host, args: CardDelete, _| async move {
                let space = args.space.unwrap_or_else(default_space);
                let fields = json!({"space": space, "board": args.board, "id": args.id});
                let reply = run(&host, "atlas.card.delete", fields).await?;
                ok(moved_to_trash(&format!("card {}", args.id), &reply))
            },
        )?
        .writes()
        .risky(|args| {
            Some(ToolRisk {
                label: "Delete a board card".to_owned(),
                detail: format!(
                    "Card {} of {} moves to the Atlas trash.",
                    text(args, "id"),
                    text(args, "board")
                ),
            })
        })
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/atlas_unfinished.json"),
            |host, _: Nothing, _| async move {
                let items: Vec<AtlasUnfinished> =
                    list(&host, "atlas.unfinished", Value::Null, "items").await?;
                let lines: Vec<_> = items
                    .iter()
                    .map(|item| {
                        let chat = if item.session_id.is_empty() {
                            "unknown"
                        } else {
                            &item.session_id
                        };
                        let sandbox = item
                            .sandbox_id
                            .as_deref()
                            .filter(|id| !id.is_empty())
                            .map(|id| format!(", sandbox {id}"))
                            .unwrap_or_default();
                        let place = if item.place.is_empty() {
                            String::new()
                        } else {
                            format!(". {}", item.place)
                        };
                        format!(
                            "- {}: \"{}\" (chat {chat}{sandbox}, updated {}){place}",
                            item.state.as_str(),
                            item.title,
                            item.updated_at
                        )
                    })
                    .collect();
                if lines.is_empty() {
                    return ok("Nothing in this project was left unfinished.");
                }
                ok(lines.join("\n"))
            },
        )?
        .reads()
        .from(UntrustedSource::File, "Atlas")
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/atlas_list_proposals.json"),
            |host, _: Nothing, _| async move {
                let items: Vec<AtlasProposal> =
                    list(&host, "atlas.proposals.list", Value::Null, "proposals").await?;
                let lines: Vec<_> = items
                    .iter()
                    .map(|item| {
                        format!(
                            "- {}: {} {}, {} ({})",
                            item.id,
                            item.space.as_str(),
                            item.path,
                            item.summary,
                            item.created_at
                        )
                    })
                    .collect();
                if lines.is_empty() {
                    return ok("No proposed changes are waiting for the user.");
                }
                ok(lines.join("\n"))
            },
        )?
        .reads()
        .from(UntrustedSource::File, "Atlas")
        .shared(),
    ])
}
