//! What a chat spends: one durable budget for the Talker, the Worker, subagents and Twin.

use std::collections::HashMap;
use std::sync::Arc;

use fl_events::{Event, EventKind, Usage, UsagePrice};
use fl_ports::{BudgetLimits, RunBudget, SessionOptions};
use fl_proto_services::twin::{TwinCharge, TwinUsage};
use fl_session::SessionBudget;

/// Adds what Twin spent: every request at its own price, and requests without a receipt.
pub fn account_twin_usage(budget: &dyn RunBudget, usage: &TwinUsage) {
    let whole = TwinCharge {
        input: usage.input,
        output: usage.output,
        cached: usage.cached,
        cost_usd: usage.cost_usd,
    };
    let charges = usage
        .charges
        .as_deref()
        .unwrap_or(std::slice::from_ref(&whole));
    for charge in charges {
        let cost = charge.cost_usd;
        let price: UsagePrice = Arc::new(move |_| cost);
        // The counts are whole and never negative.
        let used = Usage {
            input: charge.input as u64,
            output: charge.output as u64,
            cached: charge.cached as u64,
            ..Usage::default()
        };
        budget.add(&used, Some(&price));
    }
    let silent = usage.input + usage.output == 0.0
        && usage.cost_usd.is_none()
        && usage.requested != Some(false);
    let missing = usage.missing_requests.unwrap_or(u64::from(silent));
    for _ in 0..missing {
        budget.unavailable();
    }
}

/// Whether an event changed the shared budget: a run reports its own, a subagent the shared one.
pub(crate) fn changes_budget(event: &Event) -> bool {
    let inner = match &event.kind {
        EventKind::Budget { .. } => return true,
        EventKind::WorkerEvent { event } => match &event.kind {
            EventKind::SubagentEvent { event, .. } => event,
            _ => event,
        },
        EventKind::SubagentEvent { event, .. } => event,
        _ => return false,
    };
    matches!(inner.kind, EventKind::TaskBudget { .. })
}

/// The price of a model as a session with these options pays it.
pub(crate) fn price_of(
    options: &SessionOptions,
    provider: &str,
    model: &str,
) -> Option<UsagePrice> {
    let known = options
        .price_for
        .as_ref()
        .and_then(|price| price(provider, model));
    let own = provider == options.provider_id && model == options.model;
    known.or_else(|| options.price.clone().filter(|_| own))
}

/// Token and cost limits of the whole chat. The time limit holds for every run by itself.
pub(crate) fn chat_limits(limits: BudgetLimits) -> BudgetLimits {
    BudgetLimits {
        max_wall_clock_ms: None,
        ..limits
    }
}

/// The budget of a chat with everything its journal says was spent. Receipts after the last saved
/// total are added, as after a crash between the two.
pub fn conversation_budget(options: &SessionOptions, events: &[Event]) -> Arc<dyn RunBudget> {
    let ledger = SessionBudget::new(chat_limits(options.budgets), None, None);
    let saved = events
        .iter()
        .rposition(|event| matches!(event.kind, EventKind::TaskBudget { .. }));
    let (counted, rest) = events.split_at(saved.map_or(0, |at| at + 1));
    if let Some(EventKind::TaskBudget { budget }) = counted.last().map(|event| &event.kind) {
        ledger.restore(budget);
    }
    let mut replay = Replay {
        options,
        ledger: &ledger,
        routes: HashMap::new(),
    };
    for event in counted {
        replay.route(innermost(event));
    }
    for event in rest {
        replay.event(innermost(event));
    }
    Arc::new(ledger)
}

fn innermost(event: &Event) -> &Event {
    match &event.kind {
        EventKind::WorkerEvent { event } | EventKind::SubagentEvent { event, .. } => {
            innermost(event)
        }
        _ => event,
    }
}

struct Replay<'a> {
    options: &'a SessionOptions,
    ledger: &'a SessionBudget,
    /// Provider and model by session.
    routes: HashMap<&'a str, (&'a str, &'a str)>,
}

impl<'a> Replay<'a> {
    fn route(&mut self, event: &'a Event) {
        let route = match &event.kind {
            EventKind::SessionStarted(started) => (&started.provider, &started.model),
            EventKind::ModelFallback {
                provider, model, ..
            } => (provider, model),
            _ => return,
        };
        self.routes
            .insert(&event.session_id, (route.0.as_str(), route.1.as_str()));
    }

    fn event(&mut self, event: &'a Event) {
        self.route(event);
        match &event.kind {
            EventKind::Usage {
                usage,
                provider,
                model,
                ..
            } => {
                let route = self.routes.get(event.session_id.as_str());
                let own = (
                    self.options.provider_id.as_str(),
                    self.options.model.as_str(),
                );
                let route = route.copied().unwrap_or(own);
                let provider = provider.as_deref().unwrap_or(route.0);
                let model = model.as_deref().unwrap_or(route.1);
                let price = price_of(self.options, provider, model);
                self.ledger.add(usage, price.as_ref());
            }
            EventKind::UsageUnavailable { .. } => {
                self.ledger.unavailable();
            }
            EventKind::TwinActivity { activity } => {
                if let Some(usage) = &activity.usage {
                    account_twin_usage(self.ledger, usage);
                }
            }
            _ => {}
        }
    }
}
