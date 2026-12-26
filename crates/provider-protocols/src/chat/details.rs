//! The reasoning details of OpenRouter, put together from their pieces.

use serde_json::Value;

use crate::fields::{JsonObject, count, text};

/// Texts that come in pieces; the other fields of a piece replace the earlier ones.
const PIECES: [&str; 2] = ["text", "summary"];

/// Adds pieces to the details they belong to: the same number and the same type.
pub(super) fn merge_details(details: &mut Vec<Value>, pieces: &[Value]) {
    for piece in pieces {
        let known = piece.as_object().and_then(|piece| {
            let index = count(piece, "index")?;
            let mut known = details.iter_mut().filter_map(Value::as_object_mut);
            let detail = known.find(|detail| {
                let is_type = |kind| text(detail, "type").is_none_or(|known| known == kind);
                count(detail, "index") == Some(index) && text(piece, "type").is_none_or(is_type)
            })?;
            Some((detail, piece))
        });
        match known {
            Some((detail, piece)) => merge(detail, piece),
            None => details.push(piece.clone()),
        }
    }
}

fn merge(detail: &mut JsonObject, piece: &JsonObject) {
    let texts = PIECES.map(|key| {
        let field = |fields| text(fields, key).unwrap_or_default();
        (key, format!("{}{}", field(detail), field(piece)))
    });
    detail.extend(piece.clone());
    for (key, text) in texts.into_iter().filter(|(_, text)| !text.is_empty()) {
        detail.insert(key.to_owned(), text.into());
    }
}

/// The readable part of the details.
pub(super) fn details_text(pieces: &[Value]) -> String {
    pieces
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|piece| text(piece, "text").or_else(|| text(piece, "summary")))
        .collect()
}
