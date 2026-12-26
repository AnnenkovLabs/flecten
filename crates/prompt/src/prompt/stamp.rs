//! What a session stores about its prompt, so a run can be traced to the exact text.

use fl_context::InstructionKind as Loaded;
use fl_events::prompt_stamp::{
    InstructionConflict, InstructionKind, InstructionSource, InstructionStamp, PromptPart,
    PromptStamp,
};

use super::BuiltPrompt;

fn kind(kind: Loaded) -> InstructionKind {
    match kind {
        Loaded::Managed => InstructionKind::Managed,
        Loaded::User => InstructionKind::User,
        Loaded::Project => InstructionKind::Project,
        Loaded::Local => InstructionKind::Local,
        Loaded::Nested => InstructionKind::Nested,
    }
}

/// The record of a built prompt.
pub fn prompt_stamp(prompt: &BuiltPrompt, max_tokens: u64) -> PromptStamp {
    let parts = prompt.budget.parts.iter().map(|part| PromptPart {
        id: part.id.clone(),
        tokens: part.tokens,
        trimmed: part.trimmed,
        omitted: part.omitted,
    });
    let sources = prompt
        .instructions
        .sources
        .iter()
        .map(|source| InstructionSource {
            kind: kind(source.kind),
            path: source.path.to_string_lossy().into_owned(),
        });
    let conflicts = prompt
        .instructions
        .conflicts
        .iter()
        .map(|conflict| InstructionConflict {
            heading: conflict.heading.clone(),
            paths: conflict
                .paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        });
    PromptStamp {
        version: prompt.version.clone(),
        base: prompt.base.clone(),
        hash: prompt.hash.clone(),
        tokens: prompt.budget.tokens,
        max_tokens,
        over_budget: prompt.budget.over_budget,
        parts: parts.collect(),
        instructions: Some(InstructionStamp {
            sources: sources.collect(),
            conflicts: conflicts.collect(),
        }),
    }
}
