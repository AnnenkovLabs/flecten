//! The run in progress and what it spends.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use fl_base::{Abort, Error};
use fl_events::event::UsagePurpose;
use fl_events::{Event, EventKind, LoopEvent, Usage, UsagePrice};
use fl_ports::{BUDGET_ABORT, RunBudget, SessionOptions, codes};

use crate::Emit;
use crate::budget::SessionBudget;

/// The run of a session. Everybody who works for it has the same one.
pub(crate) struct ActiveRun {
    pub session_id: String,
    /// The run only answers a click in a generated summary.
    pub summary_wake: bool,
    /// Ends the run at once.
    pub controller: Abort,
    /// Ends the run after the work in progress.
    pub stop: Abort,
    /// Stops the hooks of the end of the run; set once they run.
    pub closing: OnceLock<Abort>,
    pub budget: SessionBudget,
    turns: AtomicU64,
    usage: Mutex<Usage>,
}

/// The receipt of a request beside the main one.
pub(crate) struct SideReceipt {
    pub purpose: UsagePurpose,
    pub provider: String,
    pub model: String,
    /// `None` when the provider gave no receipt.
    pub usage: Option<Usage>,
    pub price: UsagePrice,
    pub duration_ms: f64,
}

/// The reason of a run that a limit ended.
pub(crate) fn budget_abort() -> Error {
    Error::new(codes::BUDGET, BUDGET_ABORT)
}

/// The reason of a run that the user stopped.
pub(crate) fn stopped() -> Error {
    Error::new(codes::STOPPED, "stopped")
}

impl ActiveRun {
    pub fn new(
        session_id: &str,
        summary_wake: bool,
        controller: Abort,
        budget: SessionBudget,
    ) -> Self {
        Self {
            session_id: session_id.to_owned(),
            summary_wake,
            controller,
            stop: Abort::new(),
            closing: OnceLock::new(),
            budget,
            turns: AtomicU64::new(0),
            usage: Mutex::default(),
        }
    }

    pub fn turns(&self) -> u64 {
        self.turns.load(Ordering::Relaxed)
    }

    pub fn usage(&self) -> Usage {
        *self.usage.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether somebody or a limit ends the run.
    pub fn is_ending(&self) -> bool {
        self.controller.is_aborted() || self.stop.is_aborted()
    }

    /// Whether the user asked for the end.
    pub fn stop_requested(&self) -> bool {
        let reason = self.controller.reason();
        self.stop.is_aborted() || reason.is_some_and(|reason| reason.code == codes::STOPPED)
    }

    fn spend(&self, usage: &Usage) {
        let mut total = self.usage.lock().unwrap_or_else(PoisonError::into_inner);
        *total = total.add(usage);
    }

    fn event(&self, kind: EventKind) -> Event {
        Event::new(&self.session_id, kind)
    }

    fn budget_event(&self, budget: fl_events::BudgetView) -> Event {
        self.event(EventKind::Budget {
            budget: Box::new(budget),
        })
    }

    /// Tells an event of the loop and keeps the books: requests of the run and of its summaries,
    /// those without a receipt included. The budget follows its usage.
    pub fn account(&self, event: LoopEvent, options: &SessionOptions, emit: &Emit) {
        let mut event = event;
        match &mut event {
            EventKind::TurnStarted { turn } => self.turns.store(*turn, Ordering::Relaxed),
            EventKind::Usage { provider, .. } => {
                provider.get_or_insert_with(|| options.provider_id.clone());
            }
            _ => {}
        }
        let spent = match &event {
            EventKind::Usage {
                usage,
                provider,
                model,
                ..
            } => Some((*usage, price_of(options, provider, model))),
            _ => None,
        };
        let unknown = matches!(event, EventKind::UsageUnavailable { .. });
        emit(self.event(event));
        if let Some((usage, price)) = spent {
            self.spend(&usage);
            emit(self.budget_event(self.budget.add(&usage, Some(&price))));
        } else if unknown {
            emit(self.budget_event(self.budget.unavailable()));
        }
    }

    /// Keeps the books of a request beside the loop and ends the run at its limit.
    pub fn charge(&self, receipt: SideReceipt, emit: &Emit) {
        let SideReceipt {
            purpose,
            provider,
            model,
            usage,
            price,
            duration_ms,
        } = receipt;
        let Some(usage) = usage else {
            emit(self.event(EventKind::UsageUnavailable {
                purpose: Some(purpose),
                provider: Some(provider),
                model: Some(model),
            }));
            return emit(self.budget_event(self.budget.unavailable()));
        };
        self.spend(&usage);
        emit(self.event(EventKind::Usage {
            usage,
            purpose: Some(purpose),
            provider: Some(provider),
            model: Some(model),
            duration_ms: Some(duration_ms),
        }));
        emit(self.budget_event(self.budget.add(&usage, Some(&price))));
        if self.budget.exhausted().is_some() {
            self.controller.abort(budget_abort());
        }
    }
}

/// The price of a request: that of the model that answered. Another model without a price counts as
/// unpriced, not at the price of the model of the chat.
pub(crate) fn price_of(
    options: &SessionOptions,
    provider: &Option<String>,
    model: &Option<String>,
) -> UsagePrice {
    let provider = provider.as_deref().unwrap_or(&options.provider_id);
    let model = model.as_deref().unwrap_or(&options.model);
    let own = provider == options.provider_id && model == options.model;
    let listed = options
        .price_for
        .as_ref()
        .and_then(|price_for| price_for(provider, model));
    listed
        .or_else(|| options.price.clone().filter(|_| own))
        .unwrap_or_else(|| std::sync::Arc::new(|_| None))
}
