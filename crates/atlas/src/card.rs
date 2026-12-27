//! Saving one card: the person saves it whole, an agent only what it names.

use std::path::Path;

use fl_base::fs::write_atomic;
use fl_base::json::JsonObject;
use fl_base::{Abort, Error, Result, time};
use fl_proto_services::atlas::{AtlasCard, AtlasPriority};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::boards::{card_path, parse_card};
use crate::files::{AtlasCode, atlas_error, checked_path, optional_text, revision};
use crate::frontmatter::split_page;
use crate::yaml;

/// The fields an agent names. An omitted one stays as the card has it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentCard {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<AtlasPriority>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
}

/// What a card is saved from.
#[derive(Debug, Clone)]
pub enum CardInput {
    Whole(Box<AtlasCard>),
    Partial(AgentCard),
}

impl CardInput {
    pub(crate) fn fields(&self) -> Result<JsonObject> {
        let value = match self {
            Self::Whole(card) => serde_json::to_value(card),
            Self::Partial(card) => serde_json::to_value(card),
        };
        match value {
            Ok(Value::Object(map)) => Ok(map),
            _ => Err(Error::internal("a card is not an object")),
        }
    }
}

/// Every field a card has: what else its header holds is the person's own.
const CARD_FIELDS: [&str; 19] = [
    "id",
    "title",
    "status",
    "description",
    "priority",
    "projectPath",
    "sessionId",
    "milestone",
    "provider",
    "model",
    "reasoning",
    "variant",
    "attachments",
    "mentions",
    "author",
    "pullRequest",
    "createdAt",
    "updatedAt",
    "revision",
];

/// The id and revision of a saved card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedCard {
    pub id: String,
    pub revision: String,
}

/// `input` must hold `id`. `session_id` marks the write of an agent.
pub(crate) async fn save_card(
    root: &Path,
    board: &str,
    input: JsonObject,
    session_id: Option<&str>,
    signal: &Abort,
) -> Result<SavedCard> {
    let id = input
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let file = checked_path(root, Some(&card_path(board, &id)?))?;
    let written = optional_text(&file)?;
    let previous = match &written {
        Some(current) => Some(parse_card(current)?),
        None => None,
    };
    let current = previous.as_ref().and_then(|card| card.revision.as_deref());
    if let Some(expected) = input.get("revision")
        && expected.as_str() != current
    {
        return Err(atlas_error(AtlasCode::Conflict, Some(current)));
    }
    let agent = session_id.is_some();
    if agent && previous.is_none() {
        let missing: Vec<_> = ["title", "status"]
            .into_iter()
            .filter(|name| !input.contains_key(*name))
            .collect();
        if !missing.is_empty() {
            return Err(Error::invalid(format!(
                "A new card needs {}.",
                missing.join(" and ")
            )));
        }
    }
    let mut card = JsonObject::new();
    card.insert(
        "sessionId".into(),
        session_id.map_or(Value::Null, Value::from),
    );
    let author = previous.as_ref().map(|card| card.author.as_str());
    if agent && let Some(previous) = &previous {
        card.extend(CardInput::Whole(Box::new(previous.clone())).fields()?);
    }
    if agent && author == Some("user") {
        // The only field the agent may change on the person's card.
        if let Some(status) = input.get("status") {
            card.insert("status".into(), status.clone());
        }
    } else {
        card.extend(input);
    }
    let now = time::now_iso();
    let author = author.unwrap_or(if agent { "agent" } else { "user" });
    card.insert("author".into(), author.into());
    let created = previous
        .as_ref()
        .map_or_else(|| now.clone(), |card| card.created_at.clone());
    card.insert("createdAt".into(), created.into());
    card.insert("updatedAt".into(), now.into());
    card.insert("id".into(), id.clone().into());
    let mut card =
        AtlasCard::parse(Value::Object(card)).map_err(|issue| Error::invalid(issue.to_string()))?;
    let description = std::mem::take(&mut card.description);
    card.revision = None;
    let mut fields = CardInput::Whole(Box::new(card)).fields()?;
    fields.shift_remove("description");
    // Fields the person added by hand are not part of a card and stay in its file.
    if let Some(written) = &written {
        for (key, value) in split_page(written)?.fields {
            if !CARD_FIELDS.contains(&key.as_str()) {
                fields.entry(key).or_insert(value);
            }
        }
    }
    let header = yaml::block(&Value::Object(fields));
    let text = format!("---\n{}\n---\n{description}", header.trim_end());
    let next = revision(&text);
    write_atomic(&file, text.into_bytes(), None, signal).await?;
    Ok(SavedCard { id, revision: next })
}
