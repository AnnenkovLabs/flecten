//! Twin, the user's representative: what it learned and how it judges.

mod commands;
mod delegate;
mod snapshot;

pub use commands::*;
pub use delegate::*;
pub use snapshot::*;

use std::collections::HashSet;

use fl_proto::check::{ensure, len, opt_len, trimmed};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

str_enum!(TwinSourceId {
    Claude = "claude", Codex = "codex", Cursor = "cursor", Omp = "omp", Kilo = "kilo",
    Deepseek = "deepseek", Opencode = "opencode", Hermes = "hermes",
    Commandcode = "commandcode",
    #[serde(alias = "liquid")]
    Flecten = "flecten",
});
str_enum!(
    /// `calm` marks an ordinary edit or request: most taste shows without any emotion.
    #[derive(Default)]
    TwinReaction { Anger = "anger", Calm = "calm", #[default] Like = "like", Delight = "delight" }
);
str_enum!(
    /// `case`: one thing that happened. `pattern`: the same thing repeated, `basis` names the cases.
    /// `rule`: the user said it holds always or never. `hint`: an older summary, weakest evidence.
    #[derive(Default)]
    TwinLayer { Case = "case", Pattern = "pattern", Rule = "rule", #[default] Hint = "hint" }
);
str_enum!(
    #[derive(Default)]
    TwinKind { Preference = "preference", #[default] Lesson = "lesson", Decision = "decision" }
);
str_enum!(TwinEmotion { Calm = "calm", Pleased = "pleased", Angry = "angry", Furious = "furious" });

/// Most types and subtypes one session uses.
pub const TWIN_AREA_TYPES: usize = 3;
pub const TWIN_AREA_SUBTYPES: usize = 4;

/// Kind of work a case belongs to. An absent area applies everywhere.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwinArea {
    #[serde(rename = "type")]
    pub area_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
}

/// Bounds a list of areas, after each was validated.
pub fn check_twin_areas(areas: &mut [TwinArea], path: &str, key: &str) -> Result<(), Issue> {
    fl_proto::check::count(
        areas.len(),
        0,
        TWIN_AREA_TYPES + TWIN_AREA_SUBTYPES,
        path,
        key,
    )?;
    areas.iter_mut().try_for_each(|area| area.validate(path))?;
    let types: HashSet<&str> = areas.iter().map(|area| area.area_type.as_str()).collect();
    let subtypes: HashSet<&TwinArea> = areas.iter().filter(|area| area.subtype.is_some()).collect();
    let ok = types.len() <= TWIN_AREA_TYPES && subtypes.len() <= TWIN_AREA_SUBTYPES;
    ensure(
        ok,
        path,
        key,
        "One session uses at most 3 types and 4 subtypes",
    )
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TwinEvidence {
    pub source_id: TwinSourceId,
    pub session_id: String,
    pub reference: String,
    pub quote: String,
    pub digest: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preceding_assistant: Option<String>,
    /// When the words were said, in epoch milliseconds. Absent for memory stores and old cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said_at: Option<i64>,
}

fn two() -> u8 {
    2
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TwinCandidate {
    pub id: String,
    #[serde(default)]
    pub kind: TwinKind,
    #[serde(default)]
    pub layer: TwinLayer,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<TwinArea>,
    /// What the agent had done when the user reacted, and what it became afterwards.
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub basis: Vec<String>,
    #[serde(default)]
    pub reaction: TwinReaction,
    #[serde(default = "two")]
    pub strength: u8,
    #[serde(default)]
    pub voice: String,
    pub summary: String,
    pub content: String,
    pub applies_when: String,
    pub evidence: Vec<TwinEvidence>,
}

pub(crate) fn strength(value: u8, path: &str) -> Result<(), Issue> {
    ensure(
        (1..=3).contains(&value),
        path,
        "strength",
        "Expected a number from 1 to 3",
    )
}

/// The three texts every lesson has.
pub(crate) fn lesson(summary: &str, content: &str, applies: &str, path: &str) -> Result<(), Issue> {
    len(summary, 1, 300, path, "summary")?;
    len(content, 1, 2000, path, "content")?;
    len(applies, 1, 300, path, "appliesWhen")
}

impl Validate for TwinArea {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let normalize = |name: &mut String, key| {
            *name = name.to_lowercase();
            trimmed(name, 1, 60, path, key)
        };
        normalize(&mut self.area_type, "type")?;
        self.subtype
            .as_mut()
            .map_or(Ok(()), |name| normalize(name, "subtype"))
    }
}

impl Validate for TwinEvidence {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.session_id, 1, 256, path, "sessionId")?;
        len(&self.reference, 1, 1024, path, "reference")?;
        len(&self.quote, 1, 4000, path, "quote")?;
        len(&self.digest, 1, 64, path, "digest")?;
        opt_len(
            &self.preceding_assistant,
            0,
            4000,
            path,
            "precedingAssistant",
        )
    }
}

impl Validate for TwinCandidate {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 100, path, "id")?;
        self.area.validate(&fl_proto::check::join(path, "area"))?;
        len(&self.before, 0, 2000, path, "before")?;
        len(&self.after, 0, 2000, path, "after")?;
        fl_proto::check::strings(&self.basis, 12, 1, 100, path, "basis")?;
        strength(self.strength, path)?;
        len(&self.voice, 0, 600, path, "voice")?;
        lesson(&self.summary, &self.content, &self.applies_when, path)?;
        fl_proto::check::count(self.evidence.len(), 1, 4, path, "evidence")?;
        self.evidence
            .validate(&fl_proto::check::join(path, "evidence"))
    }
}

parsed!(TwinArea, TwinEvidence, TwinCandidate);
