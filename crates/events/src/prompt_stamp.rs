//! What a session stores about its system prompt, so a run can be traced to the exact prompt.

use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

use crate::number::count;

str_enum!(
    /// Where an instruction file comes from.
    InstructionKind { Managed = "managed", User = "user", Project = "project", Local = "local", Nested = "nested" }
);
str_enum!(
    /// How much of the harness a model needs around it.
    HarnessArchetype {
        FrontierMinimal = "frontier-minimal", StructuredOpen = "structured-open", GuidedSmall = "guided-small",
    }
);

/// One part of the prompt and what the budget did to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptPart {
    pub id: String,
    #[serde(deserialize_with = "count")]
    pub tokens: u64,
    pub trimmed: bool,
    pub omitted: bool,
}

/// An instruction file that went into the prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstructionSource {
    pub kind: InstructionKind,
    pub path: String,
}

/// Two files that say something under the same heading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstructionConflict {
    pub heading: String,
    pub paths: Vec<String>,
}

/// The instruction files behind a prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstructionStamp {
    pub sources: Vec<InstructionSource>,
    pub conflicts: Vec<InstructionConflict>,
}

/// Version, hash and budget of a system prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PromptStamp {
    pub version: String,
    pub base: String,
    pub hash: String,
    #[serde(deserialize_with = "count")]
    pub tokens: u64,
    #[serde(deserialize_with = "count")]
    pub max_tokens: u64,
    pub over_budget: bool,
    pub parts: Vec<PromptPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<InstructionStamp>,
}
