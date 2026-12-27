//! How much of the remaining window the output of one tool may take.

use crate::types::{PROFILE_4, TokenProfile};

const LARGE_WINDOW: u64 = 250_000;
const LARGE_WINDOW_PERCENT: u64 = 68;
const LARGE_WINDOW_MAX: u64 = 650_000;

/// The part of the window a conversation may fill before it is compacted.
///
/// A window above 250K is used in proportion, so a long run keeps its prompt cache for as long as
/// the model still reads well. `working_set` is the limit of the role from the settings.
pub fn effective_working_set_limit(window: u64, reserve: u64, working_set: Option<u64>) -> u64 {
    let api_limit = window.saturating_sub(reserve);
    let ceiling = working_set.unwrap_or(if window > LARGE_WINDOW {
        (window * LARGE_WINDOW_PERCENT / 100).min(LARGE_WINDOW_MAX)
    } else {
        api_limit
    });
    api_limit.min(ceiling)
}

/// Kinds of tool output with their own share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolOutputClass {
    Read,
    Search,
    Log,
    Bash,
    Default,
}

impl ToolOutputClass {
    /// Share of the remaining room and the floor in tokens.
    fn rule(self) -> (f64, u64) {
        match self {
            Self::Read => (0.5, 512),
            Self::Search => (0.35, 256),
            Self::Log | Self::Bash => (0.25, 192),
            Self::Default => (0.2, 128),
        }
    }
}

/// The window as it stands before the call.
#[derive(Debug, Clone, Copy)]
pub struct ToolOutputBudgetInput {
    pub context_window: u64,
    pub reserve_tokens: u64,
    pub used_tokens: u64,
    /// Calls that share the room.
    pub pending_calls: u64,
    pub profile: TokenProfile,
}

impl ToolOutputBudgetInput {
    /// One call with the default profile.
    pub fn new(context_window: u64, reserve_tokens: u64, used_tokens: u64) -> Self {
        Self {
            context_window,
            reserve_tokens,
            used_tokens,
            pending_calls: 1,
            profile: PROFILE_4,
        }
    }
}

/// The room of one output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolOutputBudget {
    pub class: ToolOutputClass,
    pub tokens: u64,
    pub chars: u64,
    pub remaining_tokens: u64,
}

/// The class of a tool by its name.
pub fn tool_output_class(name: &str) -> ToolOutputClass {
    match name.to_lowercase().as_str() {
        "read" | "media_read" => ToolOutputClass::Read,
        "grep" | "glob" | "web_search" => ToolOutputClass::Search,
        "bash" => ToolOutputClass::Bash,
        "terminal" | "web" | "web_fetch" => ToolOutputClass::Log,
        _ => ToolOutputClass::Default,
    }
}

/// The tokens and characters one output of `class` may take now.
pub fn tool_output_budget(
    input: ToolOutputBudgetInput,
    class: ToolOutputClass,
) -> ToolOutputBudget {
    let remaining = input
        .context_window
        .saturating_sub(input.reserve_tokens)
        .saturating_sub(input.used_tokens);
    let (share, min) = class.rule();
    let share = (remaining as f64 * share / input.pending_calls.max(1) as f64).floor() as u64;
    let tokens = remaining.min(share.max(min));
    ToolOutputBudget {
        class,
        tokens,
        chars: (tokens as f64 * input.profile.chars_per_token).floor() as u64,
        remaining_tokens: remaining,
    }
}
