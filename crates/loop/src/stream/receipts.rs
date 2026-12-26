//! What the provider says about the cost and the route of a request.

use std::collections::HashSet;

use fl_events::provider::{ProviderResponse, ReportedUsage};
use fl_events::{EventKind, Usage};
use fl_ports::EventSink;

/// The provider and the model that answer, as far as events name them.
struct Route {
    provider: Option<String>,
    model: String,
}

pub(super) struct Receipts<'a> {
    emit: EventSink,
    /// The usage of the run, which grows with every receipt.
    total: &'a mut Usage,
    /// The last receipt of the provider.
    pub last: Option<Usage>,
    /// A fallback answered instead of the provider of the run.
    pub was_routed: bool,
    route: Route,
    /// Input and lasting output of the request, as the provider counted them.
    counted: (u64, u64),
    responses: HashSet<String>,
    is_missing_reported: bool,
}

impl<'a> Receipts<'a> {
    pub fn new(model: &str, emit: EventSink, total: &'a mut Usage) -> Self {
        Self {
            emit,
            total,
            last: None,
            was_routed: false,
            route: Route {
                provider: None,
                model: model.to_owned(),
            },
            counted: (0, 0),
            responses: HashSet::new(),
            is_missing_reported: false,
        }
    }

    /// Another provider or model goes on with the request.
    pub fn reroute(&mut self, provider: String, model: String, reason: String) {
        self.route = Route {
            provider: Some(provider.clone()),
            model: model.clone(),
        };
        self.was_routed = true;
        self.counted = (0, 0);
        (self.emit)(EventKind::ModelFallback {
            provider,
            model,
            reason,
        });
    }

    /// Adds a receipt to the usage of the run.
    pub fn charge(&mut self, provider: Option<String>, model: Option<String>, usage: Usage) {
        self.last = Some(usage);
        *self.total = self.total.add(&usage);
        // Later receipts of one request may leave a side out.
        if usage.input > 0 {
            self.counted.0 = usage.input;
        }
        if usage.output > 0 {
            self.counted.1 = usage.output.saturating_sub(usage.reasoning.unwrap_or(0));
        }
        (self.emit)(EventKind::Usage {
            usage,
            purpose: None,
            provider: provider
                .filter(|provider| !provider.is_empty())
                .or_else(|| self.route.provider.clone()),
            model: Some(model.unwrap_or_else(|| self.route.model.clone())),
            duration_ms: None,
        });
    }

    /// Records the evidence of one attempt, once.
    pub fn record(&mut self, response: Box<ProviderResponse>) {
        let key = response.attempt_id.clone().or(response.request_id.clone());
        if !self
            .responses
            .insert(key.unwrap_or_else(|| "unidentified".to_owned()))
        {
            return;
        }
        let is_missing =
            response.usage == ReportedUsage::Missing && response.requested != Some(false);
        let missing = is_missing.then(|| EventKind::UsageUnavailable {
            purpose: None,
            provider: response
                .provider
                .clone()
                .or_else(|| self.route.provider.clone()),
            model: Some(
                response
                    .model
                    .clone()
                    .unwrap_or_else(|| self.route.model.clone()),
            ),
        });
        (self.emit)(EventKind::ProviderResponse { response });
        if let Some(missing) = missing {
            (self.emit)(missing);
            self.is_missing_reported = true;
        }
    }

    pub fn has_responses(&self) -> bool {
        !self.responses.is_empty()
    }

    /// Says that nobody knows what the request cost, when no receipt came.
    pub fn report_missing_usage(&self) {
        if self.last.is_none() && !self.is_missing_reported && self.responses.is_empty() {
            (self.emit)(EventKind::UsageUnavailable {
                purpose: None,
                provider: self.route.provider.clone(),
                model: Some(self.route.model.clone()),
            });
        }
    }

    /// Tokens of the request with the part of its answer that later requests carry; zero without a
    /// count of the input.
    pub fn counted_tokens(&self) -> u64 {
        match self.counted {
            (0, _) => 0,
            (input, output) => input + output,
        }
    }
}
