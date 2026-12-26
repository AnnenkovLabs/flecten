//! Twin, who answers and reviews in the place of the user.

use fl_base::{Abort, BoxFuture, Result};
use fl_proto_services::twin::{
    TwinCandidate, TwinDecision, TwinDelegateInput, TwinEpisode, TwinSnapshot, TwinUsage,
};

/// Detail of the error of a failed request. A refused or cut answer can still be billed.
#[derive(Debug, Clone, PartialEq)]
pub struct TwinFailure {
    pub usage: TwinUsage,
    pub provider: String,
    pub model: String,
    /// The answer went in circles and was cut there.
    pub repetition: bool,
}

/// What Twin learned from one episode.
#[derive(Debug, Clone, PartialEq)]
pub struct TwinLesson {
    pub added: Vec<TwinCandidate>,
    pub usage: TwinUsage,
}

/// Twin as a chat uses it.
pub trait Twin: Send + Sync {
    /// Settings and state.
    fn snapshot(&self) -> BoxFuture<'static, Result<TwinSnapshot>>;

    /// Decides in the place of the user. An error after a request has a [`TwinFailure`] as detail.
    fn delegate(
        &self,
        input: TwinDelegateInput,
        signal: Abort,
    ) -> BoxFuture<'static, Result<TwinDecision>>;

    /// Learns from what the user did; `None` when learning is off. Errors are those of `delegate`.
    fn observe(
        &self,
        episode: TwinEpisode,
        signal: Option<Abort>,
    ) -> BoxFuture<'static, Result<Option<TwinLesson>>>;

    /// Frees what Twin keeps for a chat, such as its browser.
    fn release(&self, chat_id: &str) -> BoxFuture<'static, Result<()>>;
}
