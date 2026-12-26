//! What a candidate rests on: the quotes it names, and what they allow it to be.

use std::collections::{HashMap, HashSet};

use fl_base::hash::sha256_hex;
use fl_base::{Result, utf16};
use fl_proto_services::twin::{TwinArea, TwinCandidate, TwinEvidence, TwinLayer, TwinReaction};
use fl_twin_data::SourceMessage;
use serde::Serialize;

fn one_line(text: &str) -> String {
    let words = text.split([' ', '\r', '\n', '\t']);
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// Finds the message a quote is from. A model can name the wrong one, or change the white space;
/// then the message itself is the quote.
pub(crate) fn find_quote<'a>(
    batch: &'a [SourceMessage],
    id: &str,
    quote: &str,
) -> Option<(&'a SourceMessage, String)> {
    let named = batch.iter().find(|message| message.id == id);
    if let Some(named) = named.filter(|message| message.text.contains(quote)) {
        return Some((named, quote.to_owned()));
    }
    let words = one_line(quote);
    if utf16::len(&words) < 4 {
        return None;
    }
    let start = |message: &SourceMessage| utf16::head(&message.text, 4000).to_owned();
    if let Some(named) = named.filter(|message| one_line(&message.text).contains(&words)) {
        return Some((named, start(named)));
    }
    batch.iter().find_map(|message| {
        if message.text.contains(quote) {
            return Some((message, quote.to_owned()));
        }
        one_line(&message.text)
            .contains(&words)
            .then(|| (message, start(message)))
    })
}

/// A pattern needs the same thing in two different sessions. Anything less is one case, whatever
/// the model says.
pub(crate) fn earned_layer(
    claimed: TwinLayer,
    basis: &[String],
    evidence: &[TwinEvidence],
    known: &HashMap<&str, &TwinCandidate>,
) -> (TwinLayer, Vec<String>) {
    if claimed != TwinLayer::Pattern {
        return (claimed, Vec::new());
    }
    let mut seen = HashSet::new();
    let cases = basis.iter().filter_map(|id| known.get(id.as_str()));
    let cases: Vec<&&TwinCandidate> = cases
        .filter(|case| case.layer == TwinLayer::Case && seen.insert(case.id.as_str()))
        .collect();
    let earlier = cases.iter().flat_map(|case| &case.evidence);
    let sessions: HashSet<&str> = evidence
        .iter()
        .chain(earlier)
        .map(|item| item.session_id.as_str())
        .collect();
    if cases.is_empty() || sessions.len() < 2 {
        return (TwinLayer::Case, Vec::new());
    }
    (
        TwinLayer::Pattern,
        cases.iter().map(|case| case.id.clone()).collect(),
    )
}

/// The fields that name a candidate, in the order that existing libraries were hashed in.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Body<'a> {
    reaction: TwinReaction,
    strength: u8,
    voice: &'a str,
    summary: &'a str,
    content: &'a str,
    applies_when: &'a str,
    before: &'a str,
    after: &'a str,
    evidence: Vec<BodyEvidence<'a>>,
    layer: TwinLayer,
    basis: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<&'a TwinArea>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BodyEvidence<'a> {
    source_id: &'a str,
    session_id: &'a str,
    reference: &'a str,
    digest: &'a str,
    quote: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    preceding_assistant: Option<&'a str>,
}

/// The name of a candidate: the same lesson from the same words is one candidate.
pub(crate) fn candidate_id(candidate: &TwinCandidate) -> Result<String> {
    let evidence = candidate.evidence.iter().map(|item| BodyEvidence {
        source_id: item.source_id.as_str(),
        session_id: &item.session_id,
        reference: &item.reference,
        digest: &item.digest,
        quote: &item.quote,
        preceding_assistant: item.preceding_assistant.as_deref(),
    });
    let body = serde_json::to_string(&Body {
        reaction: candidate.reaction,
        strength: candidate.strength,
        voice: &candidate.voice,
        summary: &candidate.summary,
        content: &candidate.content,
        applies_when: &candidate.applies_when,
        before: &candidate.before,
        after: &candidate.after,
        evidence: evidence.collect(),
        layer: candidate.layer,
        basis: &candidate.basis,
        area: candidate.area.as_ref(),
    })?;
    Ok(sha256_hex(body.as_bytes())[..40].to_owned())
}
