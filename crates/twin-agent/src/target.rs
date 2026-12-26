//! A model that Twin asks.

use fl_agent_services::SessionModelOptions;
use fl_base::Error;
use fl_events::Usage;
use fl_ports::{LoopLimits, TerminalSettings, ToolLimits, TwinFailure};
use fl_proto_services::twin::TwinUsage;

/// The model with everything a long-lived agent on it needs.
#[derive(Clone)]
pub struct TwinTarget {
    pub model: SessionModelOptions,
    pub limits: ToolLimits,
    pub run_loop: LoopLimits,
    pub terminal: Option<TerminalSettings>,
}

impl TwinTarget {
    /// Whether both stand for one model of one provider.
    pub(crate) fn is_same_model(&self, other: &Self) -> bool {
        self.model.provider_id == other.model.provider_id && self.model.model == other.model.model
    }

    /// What a request to `model` of `provider` cost, which failover can make another one.
    pub(crate) fn cost(&self, provider: &str, model: &str, usage: &Usage) -> Option<f64> {
        let own = &self.model;
        match (own.price_for)(provider, model) {
            Some(price) => price(usage),
            None if provider == own.provider_id && model == own.model => (own.price)(usage),
            None => None,
        }
    }

    /// `error` with what its requests cost, so that the budget of the chat can count them.
    pub(crate) fn failure(&self, error: Error, usage: TwinUsage, repetition: bool) -> Error {
        let detail = TwinFailure {
            usage,
            provider: self.model.provider_id.clone(),
            model: self.model.model.clone(),
            repetition: repetition || inner(&error).is_some_and(|failure| failure.repetition),
        };
        Error::new(error.code, error.message.clone())
            .with_detail(detail)
            .with_source(error)
    }
}

/// What the requests before an error cost, when there were any.
pub(crate) fn inner(error: &Error) -> Option<&TwinFailure> {
    error.detail()
}
