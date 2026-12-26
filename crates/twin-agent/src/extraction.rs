//! Turns what a model says it learned into candidates, as far as real quotes support them.

use std::collections::HashMap;

use fl_base::json::parse_as;
use fl_base::strings::trim;
use fl_base::{Error, Result};
use fl_events::provider::StructuredOutputFormat;
use fl_proto::check::{count, ensure, join, len, strings};
use fl_proto::{Issue, Validate, parsed};
use fl_proto_services::twin::{
    TwinArea, TwinCandidate, TwinEvidence, TwinKind, TwinLayer, TwinReaction,
};
use fl_twin_data::SourceMessage;
use serde::Deserialize;
use serde_json::Value;

use crate::answer::is_clean;
use crate::evidence::{candidate_id, earned_layer, find_quote};

/// The shape a learning request asks for.
pub(crate) fn extraction_format() -> StructuredOutputFormat {
    // The schema ships with the program; a broken one is found by the tests.
    parse_as(&fl_base::schema!("model/twin_extraction.json"))
        .unwrap_or_else(|error| panic!("Invalid extraction schema: {error}"))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Quote {
    source_message_id: String,
    quote: String,
}

fn case() -> TwinLayer {
    TwinLayer::Case
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Proposed {
    #[serde(default = "case")]
    layer: TwinLayer,
    #[serde(default, rename = "type")]
    area_type: String,
    #[serde(default)]
    subtype: String,
    reaction: TwinReaction,
    strength: u8,
    #[serde(default)]
    voice: String,
    summary: String,
    content: String,
    applies_when: String,
    #[serde(default)]
    before: String,
    #[serde(default)]
    after: String,
    #[serde(default)]
    basis: Vec<String>,
    #[serde(default)]
    contradicts: Vec<String>,
    evidence: Vec<Quote>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Extraction {
    candidates: Vec<Proposed>,
}

impl Validate for Proposed {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.layer != TwinLayer::Hint,
            path,
            "layer",
            "Expected case, pattern or rule",
        )?;
        len(&self.area_type, 0, 60, path, "type")?;
        len(&self.subtype, 0, 60, path, "subtype")?;
        ensure(
            (1..=3).contains(&self.strength),
            path,
            "strength",
            "Expected a number from 1 to 3",
        )?;
        len(&self.voice, 0, 600, path, "voice")?;
        len(&self.summary, 1, 300, path, "summary")?;
        len(&self.content, 1, 2000, path, "content")?;
        len(&self.applies_when, 1, 300, path, "appliesWhen")?;
        len(&self.before, 0, 2000, path, "before")?;
        len(&self.after, 0, 2000, path, "after")?;
        strings(&self.basis, 12, 0, 100, path, "basis")?;
        strings(&self.contradicts, 12, 0, 100, path, "contradicts")?;
        count(self.evidence.len(), 1, 4, path, "evidence")?;
        self.evidence.iter().try_for_each(|item| {
            len(
                &item.source_message_id,
                1,
                usize::MAX,
                path,
                "sourceMessageId",
            )?;
            len(&item.quote, 1, 4000, path, "quote")
        })
    }
}

impl Validate for Extraction {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.candidates.len(), 0, 16, path, "candidates")?;
        self.candidates.validate(&join(path, "candidates"))
    }
}

parsed!(Extraction);

/// What one batch taught.
#[derive(Debug, Default)]
pub(crate) struct Accepted {
    pub candidates: Vec<TwinCandidate>,
    /// Generalizations that the new words disprove.
    pub retired: Vec<String>,
}

fn area(proposed: &Proposed) -> Result<Option<TwinArea>> {
    if trim(&proposed.area_type).is_empty() {
        return Ok(None);
    }
    let mut area = TwinArea {
        area_type: proposed.area_type.clone(),
        subtype: Some(proposed.subtype.clone()).filter(|subtype| !trim(subtype).is_empty()),
    };
    area.validate("area")?;
    Ok(Some(area))
}

/// Keeps only what a real quote supports. Fails when the single candidate of a `strict` batch made
/// its evidence up.
pub(crate) fn accept_extraction(
    value: Value,
    batch: &[SourceMessage],
    known: &[TwinCandidate],
    secrets: &[String],
    strict: bool,
) -> Result<Accepted> {
    let Extraction { candidates } = Extraction::parse(value)?;
    let is_only = candidates.len() == 1;
    let known: HashMap<&str, &TwinCandidate> = known
        .iter()
        .map(|entry| (entry.id.as_str(), entry))
        .collect();
    let mut accepted = Accepted::default();
    for proposed in candidates {
        let quotes = proposed
            .evidence
            .iter()
            .filter_map(|item| find_quote(batch, &item.source_message_id, &item.quote));
        let evidence: Vec<TwinEvidence> = quotes
            .map(|(source, quote)| TwinEvidence {
                source_id: source.source_id,
                session_id: source.session_id.clone(),
                reference: source.reference.clone(),
                quote,
                digest: source.digest.clone(),
                preceding_assistant: source
                    .preceding_assistant
                    .clone()
                    .filter(|text| !text.is_empty()),
            })
            .collect();
        if evidence.is_empty() {
            if strict && is_only {
                return Err(Error::invalid(
                    "Twin returned a quote that does not occur in its named user source. No candidates were saved.",
                ));
            }
            continue;
        }
        let (layer, basis) = earned_layer(proposed.layer, &proposed.basis, &evidence, &known);
        let area = area(&proposed)?;
        let mut candidate = TwinCandidate {
            id: String::new(),
            kind: TwinKind::Lesson,
            layer,
            area,
            before: proposed.before,
            after: proposed.after,
            basis,
            reaction: proposed.reaction,
            strength: proposed.strength,
            voice: proposed.voice,
            summary: proposed.summary,
            content: proposed.content,
            applies_when: proposed.applies_when,
            evidence,
        };
        candidate.id = candidate_id(&candidate)?;
        candidate.validate("")?;
        if !is_clean(&serde_json::to_value(&candidate)?, secrets) {
            continue;
        }
        let generalizes = |id: &String| {
            known
                .get(id.as_str())
                .is_some_and(|entry| matches!(entry.layer, TwinLayer::Pattern | TwinLayer::Hint))
        };
        accepted
            .retired
            .extend(proposed.contradicts.into_iter().filter(generalizes));
        accepted.candidates.push(candidate);
    }
    Ok(accepted)
}

#[cfg(test)]
mod tests;
