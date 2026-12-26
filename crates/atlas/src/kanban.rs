//! Boards of the earlier Kanban, read from its exported state.

use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use fl_proto_services::atlas::{AtlasBoardMeta, AtlasCard};
use serde_json::{Value, json};

use crate::boards::{parse_json, parse_meta};

pub(crate) struct LegacyBoard {
    pub meta: AtlasBoardMeta,
    /// The project of a board of one project.
    pub project: Option<String>,
    pub cards: Vec<JsonObject>,
}

fn invalid(what: &str) -> Error {
    Error::invalid(format!("Invalid Kanban state: {what}"))
}

/// The whole state is checked before anything is written.
pub(crate) fn read_state(input: Value) -> Result<Vec<LegacyBoard>> {
    let state = match input {
        Value::String(text) => parse_json(&text)?,
        value => value,
    };
    if state["version"].as_f64() != Some(1.0) {
        return Err(invalid("version"));
    }
    let boards = state["boards"]
        .as_array()
        .ok_or_else(|| invalid("boards"))?;
    boards.iter().map(board).collect()
}

fn board(value: &Value) -> Result<LegacyBoard> {
    let scope = &value["scope"];
    let project = match scope["kind"].as_str() {
        Some("project") => Some(
            scope["path"]
                .as_str()
                .ok_or_else(|| invalid("scope"))?
                .to_owned(),
        ),
        Some("projects") if scope["paths"].is_array() => None,
        Some("all") => None,
        _ => return Err(invalid("scope")),
    };
    let cards = match &value["cards"] {
        Value::Null if value.get("cards").is_none() => Vec::new(),
        Value::Array(cards) => cards.iter().map(card).collect::<Result<_>>()?,
        _ => return Err(invalid("cards")),
    };
    Ok(LegacyBoard {
        meta: parse_meta(value.clone())?,
        project,
        cards,
    })
}

fn card(value: &Value) -> Result<JsonObject> {
    let mut card = value.as_object().ok_or_else(|| invalid("card"))?.clone();
    let status = card
        .shift_remove("columnId")
        .ok_or_else(|| invalid("columnId"))?;
    let prompt = card.shift_remove("prompt");
    let description = card
        .get("description")
        .cloned()
        .or(prompt)
        .unwrap_or(json!(""));
    card.shift_remove("revision");
    card.insert("status".into(), status);
    card.insert("description".into(), description);
    let parsed = AtlasCard::parse(Value::Object(card.clone()))
        .map_err(|issue| Error::invalid(issue.to_string()))?;
    let Ok(Value::Object(fields)) = serde_json::to_value(parsed) else {
        return Err(invalid("card"));
    };
    Ok(fields)
}
