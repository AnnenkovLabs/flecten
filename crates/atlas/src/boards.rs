//! Boards on disk: `boards/<slug>/board.json` and one Markdown file per card.

use std::path::Path;

use fl_base::fs::write_atomic;
use fl_base::json::stringify_pretty;
use fl_base::{Abort, Error, Result, time};
use fl_proto_services::atlas::{AtlasBoard, AtlasBoardMeta, AtlasCard, AtlasSpace};
use serde_json::Value;

use crate::files::{
    checked_path, children, invalid_path, optional_text, revision, segment, text, valid_path,
};
use crate::frontmatter::split_page;

/// `boards/<slug>`, or a refusal.
pub fn board_path(path: &str) -> Result<&str> {
    let parts: Vec<_> = valid_path(path)?.split('/').collect();
    match parts.as_slice() {
        ["boards", _] => Ok(path),
        _ => Err(invalid_path()),
    }
}

/// The file of a card.
pub fn card_path(board: &str, id: &str) -> Result<String> {
    Ok(format!("{}/cards/{}.md", board_path(board)?, segment(id)?))
}

/// A card path divided into its board and id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardLocation {
    pub board: String,
    pub id: String,
}

/// The board and id behind a card path.
pub fn card_location(path: &str) -> Option<CardLocation> {
    let parts: Vec<_> = path.split('/').collect();
    let ["boards", board, "cards", file] = parts.as_slice() else {
        return None;
    };
    Some(CardLocation {
        board: format!("boards/{board}"),
        id: file.strip_suffix(".md")?.to_owned(),
    })
}

pub(crate) fn parse_json(text: &str) -> Result<Value> {
    fl_base::json::from_str(text).map_err(|error| Error::invalid(error.to_string()))
}

pub(crate) fn parse_meta(value: Value) -> Result<AtlasBoardMeta> {
    AtlasBoardMeta::parse(value).map_err(|issue| Error::invalid(issue.to_string()))
}

pub(crate) fn board_meta(root: &Path, path: &str) -> Result<AtlasBoardMeta> {
    let file = checked_path(root, Some(&format!("{}/board.json", board_path(path)?)))?;
    parse_meta(parse_json(&text(&file)?)?)
}

pub(crate) fn parse_card(text: &str) -> Result<AtlasCard> {
    let page = split_page(text)?;
    let mut fields = page.fields;
    let body = if page.body.trim().is_empty() {
        ""
    } else {
        page.body
    };
    fields.insert("description".into(), body.into());
    fields.insert("revision".into(), revision(text).into());
    AtlasCard::parse(Value::Object(fields)).map_err(|issue| Error::invalid(issue.to_string()))
}

pub(crate) fn read_board(
    root: &Path,
    space: AtlasSpace,
    path: &str,
    signal: &Abort,
) -> Result<AtlasBoard> {
    let meta = board_meta(root, path)?;
    let mut cards = Vec::new();
    for file in children(&checked_path(root, Some(&format!("{path}/cards")))?)? {
        signal.check()?;
        if file.kind != fl_base::fs::EntryKind::File || !file.name.ends_with(".md") {
            continue;
        }
        let target = checked_path(root, Some(&format!("{path}/cards/{}", file.name)))?;
        cards.push(parse_card(&text(&target)?)?);
    }
    Ok(AtlasBoard {
        meta,
        space,
        path: path.to_owned(),
        cards,
    })
}

pub(crate) async fn save_board(
    root: &Path,
    path: &str,
    board: AtlasBoardMeta,
    signal: &Abort,
) -> Result<()> {
    let file = checked_path(root, Some(&format!("{}/board.json", board_path(path)?)))?;
    let previous = match optional_text(&file)? {
        Some(current) => Some(parse_meta(parse_json(&current)?)?),
        None => None,
    };
    let now = time::now_iso();
    let meta = AtlasBoardMeta {
        created_at: previous.map_or_else(|| now.clone(), |meta| meta.created_at),
        updated_at: now,
        ..board
    };
    let meta = serde_json::to_value(meta).map_err(|error| Error::internal(error.to_string()))?;
    let meta = parse_meta(meta)?;
    let value = serde_json::to_value(meta).map_err(|error| Error::internal(error.to_string()))?;
    let cards = checked_path(root, Some(&format!("{path}/cards")))?;
    std::fs::create_dir_all(&cards).map_err(|error| Error::file("create", &cards, error))?;
    write_atomic(&file, stringify_pretty(&value).into_bytes(), None, signal).await
}
