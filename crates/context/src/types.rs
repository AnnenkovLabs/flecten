//! Token profiles and the inputs and outcomes of compaction.

use fl_base::{Abort, BoxFuture, Result};
use fl_events::Message;
use fl_events::page_command::ActivePage;

pub use fl_text::TokenEstimate;

/// How many characters a model averages per token.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TokenProfile {
    pub id: &'static str,
    pub chars_per_token: f64,
}

/// The usual profile.
pub const PROFILE_4: TokenProfile = TokenProfile {
    id: "char4",
    chars_per_token: 4.0,
};
/// The profile of models with denser tokens.
pub const PROFILE_3: TokenProfile = TokenProfile {
    id: "char3",
    chars_per_token: 3.0,
};
/// Every known profile.
pub const TOKEN_PROFILES: [TokenProfile; 2] = [PROFILE_4, PROFILE_3];

/// Failures in a row after which compaction stops trying.
pub const MAX_CONSECUTIVE_FAILURES: u32 = 3;
/// Newest tool results that compaction never cuts.
pub const DEFAULT_KEEP_RECENT_TOOL_RESULTS: usize = 3;
/// Older tool results above this size are cut to an excerpt.
pub const DEFAULT_OLD_TOOL_OUTPUT_TOKENS: u64 = 400;

/// What a summarizer gets besides the messages.
#[derive(Debug, Clone)]
pub struct SummarizeContext<'a> {
    pub profile: TokenProfile,
    pub target_tokens: u64,
    pub signal: Abort,
    /// Full span before summary-only pruning, for lossless session archives.
    pub archive_messages: &'a [Message],
    /// Stored in the summary as `activeMcpTools`.
    pub loaded_tools: Option<Vec<String>>,
    pub active_page: Option<ActivePage>,
}

/// Writes the summary that replaces the old part of a history.
pub trait Summarize: Send + Sync {
    fn summarize<'a>(
        &'a self,
        old_messages: &'a [Message],
        context: SummarizeContext<'a>,
    ) -> BoxFuture<'a, Result<String>>;
}

/// One compaction request.
pub struct CompactInput<'a> {
    pub system: &'a str,
    pub messages: &'a [Message],
    pub budget: u64,
    pub reserve: u64,
    pub summarize: &'a dyn Summarize,
    pub profile: TokenProfile,
    /// Where the current page starts; `None` is the last message of the human.
    pub page_start: Option<usize>,
    pub keep_recent_tool_results: usize,
    pub old_tool_output_tokens: u64,
    pub signal: Abort,
    /// A completed semantic page is checkpointed even when its short summary is larger.
    pub force: bool,
}

impl<'a> CompactInput<'a> {
    /// A request with the default profile and limits.
    pub fn new(
        system: &'a str,
        messages: &'a [Message],
        budget: u64,
        reserve: u64,
        summarize: &'a dyn Summarize,
    ) -> Self {
        Self {
            system,
            messages,
            budget,
            reserve,
            summarize,
            profile: PROFILE_4,
            page_start: None,
            keep_recent_tool_results: DEFAULT_KEEP_RECENT_TOOL_RESULTS,
            old_tool_output_tokens: DEFAULT_OLD_TOOL_OUTPUT_TOKENS,
            signal: Abort::new(),
            force: false,
        }
    }
}

/// A compaction that went through, also when there was nothing to compact.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactResult {
    pub messages: Vec<Message>,
    pub summary: Option<String>,
    pub pruned: usize,
    pub compacted: bool,
    pub estimated: TokenEstimate,
}

/// Why compaction did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactFailureCode {
    CircuitOpen,
    SummarizeFailed,
    NoReduction,
    Aborted,
    InvalidBudget,
}

impl CompactFailureCode {
    /// The name shown in events and errors.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CircuitOpen => "circuit_open",
            Self::SummarizeFailed => "summarize_failed",
            Self::NoReduction => "no_reduction",
            Self::Aborted => "aborted",
            Self::InvalidBudget => "invalid_budget",
        }
    }
}

/// A failed compaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactFailure {
    pub code: CompactFailureCode,
    pub message: String,
    pub attempts: u32,
}

/// The outcome of `compact_messages`.
pub type CompactOutcome = std::result::Result<CompactResult, CompactFailure>;

/// The circuit breaker of one chat.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompactionState {
    pub failures: u32,
    pub open: bool,
}
