//! What the requests for one summary reported about themselves.

use std::collections::HashSet;

use fl_base::Error;
use fl_events::event::UsagePurpose;
use fl_events::provider::{ModelEvent, ProviderResponse, ReportedUsage, response_of_error};
use fl_events::{EventKind, LoopEvent};

/// Passes on every receipt of the requests for one summary, each once, and says so when none came.
pub struct SummaryReceipts<'a> {
    emit: &'a (dyn Fn(LoopEvent) + Send + Sync),
    seen: HashSet<String>,
    route: (Option<String>, String),
    usage: bool,
    response: bool,
    missing: bool,
}

impl<'a> SummaryReceipts<'a> {
    /// `model` is the one that is asked; a fallback reports itself.
    pub fn new(emit: &'a (dyn Fn(LoopEvent) + Send + Sync), model: &str) -> Self {
        Self {
            emit,
            seen: HashSet::new(),
            route: (None, model.to_owned()),
            usage: false,
            response: false,
            missing: false,
        }
    }

    fn response(&mut self, response: ProviderResponse) {
        let key = response
            .attempt_id
            .clone()
            .or_else(|| response.request_id.clone());
        if !self
            .seen
            .insert(key.unwrap_or_else(|| "unidentified".to_owned()))
        {
            return;
        }
        self.response = true;
        let missing = response.usage == ReportedUsage::Missing && response.requested != Some(false);
        let provider = response.provider.clone().or_else(|| self.route.0.clone());
        let model = response
            .model
            .clone()
            .unwrap_or_else(|| self.route.1.clone());
        (self.emit)(EventKind::ProviderResponse {
            response: Box::new(response),
        });
        if missing {
            self.missing = true;
            (self.emit)(unavailable(provider, model));
        }
    }

    /// Takes what an event of the answer says about the request; the text is left to the caller.
    pub fn note(&mut self, event: ModelEvent) {
        match event {
            ModelEvent::Usage {
                provider,
                model,
                usage,
                ..
            } => {
                self.usage = true;
                (self.emit)(EventKind::Usage {
                    usage,
                    purpose: Some(UsagePurpose::Compaction),
                    provider: provider.or_else(|| self.route.0.clone()),
                    model: Some(model.unwrap_or_else(|| self.route.1.clone())),
                    duration_ms: None,
                });
            }
            ModelEvent::Route {
                provider, model, ..
            } => self.route = (Some(provider), model),
            ModelEvent::Response { response } => self.response(*response),
            ModelEvent::Done {
                response: Some(response),
                ..
            } => self.response(*response),
            _ => {}
        }
    }

    /// Takes the evidence a failed request left, unless a response already told as much.
    pub fn failed(&mut self, error: &Error) {
        if !self.response
            && let Some(response) = response_of_error(error)
        {
            self.response(response);
        }
    }

    /// Ends the count: a summary nobody accounted for has an unknown cost.
    pub fn finish(self) {
        if !self.usage && !self.missing && !self.response {
            let (provider, model) = self.route;
            (self.emit)(unavailable(provider, model));
        }
    }
}

fn unavailable(provider: Option<String>, model: String) -> EventKind {
    EventKind::UsageUnavailable {
        purpose: Some(UsagePurpose::Compaction),
        provider,
        model: Some(model),
    }
}
