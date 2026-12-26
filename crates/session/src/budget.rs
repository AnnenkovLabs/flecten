//! The limits of a run in tokens, money and time, and what it spent.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::json::to_fixed;
use fl_base::time::now_ms;
use fl_events::run_result::{
    AccountingStatus, BudgetAccounting, BudgetAmounts, BudgetKind, BudgetSpent,
};
use fl_events::{BudgetView, Usage, UsagePrice};
use fl_ports::{BudgetLimits, OnDrop, RunBudget};

/// Reads a clock in milliseconds.
pub type NowMs = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The budget of a run. The loop asks before every model request, so a run never starts one past a
/// limit; the time also ends a request or a tool that is in progress.
#[derive(Clone)]
pub struct SessionBudget(Arc<Inner>);

struct Inner {
    price: Option<UsagePrice>,
    now: NowMs,
    started: i64,
    parent: Option<Arc<dyn RunBudget>>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    limits: BudgetLimits,
    usage: Usage,
    cost_usd: Option<f64>,
    missing: u64,
    unpriced: u64,
    exceeded: Option<BudgetKind>,
}

impl SessionBudget {
    /// A budget that starts now. What it spends also counts for `parent`.
    pub fn new(
        limits: BudgetLimits,
        price: Option<UsagePrice>,
        parent: Option<Arc<dyn RunBudget>>,
    ) -> Self {
        Self::with_clock(limits, price, parent, Arc::new(now_ms))
    }

    /// `new` with a clock of the caller.
    pub fn with_clock(
        limits: BudgetLimits,
        price: Option<UsagePrice>,
        parent: Option<Arc<dyn RunBudget>>,
        now: NowMs,
    ) -> Self {
        Self(Arc::new(Inner {
            price,
            started: now(),
            now,
            parent,
            state: Mutex::new(State {
                limits,
                ..State::default()
            }),
        }))
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn view(&self, state: &State) -> BudgetView {
        let tokens = state.usage.input.saturating_add(state.usage.output);
        let cost_usd = (state.unpriced == 0 && state.missing == 0)
            .then(|| {
                state.cost_usd.or_else(|| {
                    self.price
                        .as_ref()
                        .and_then(|price| price(&Usage::default()))
                })
            })
            .flatten();
        let wall_clock_ms = u64::try_from((self.now)() - self.started).unwrap_or(0);
        let limits = BudgetAmounts {
            tokens: state.limits.max_tokens,
            cost_usd: state.limits.max_cost_usd,
            wall_clock_ms: state.limits.max_wall_clock_ms,
        };
        BudgetView {
            limits,
            spent: BudgetSpent {
                tokens,
                cost_usd,
                wall_clock_ms,
            },
            remaining: BudgetAmounts {
                tokens: limits.tokens.map(|limit| limit.saturating_sub(tokens)),
                cost_usd: limits
                    .cost_usd
                    .zip(cost_usd)
                    .map(|(limit, cost)| (limit - cost).max(0.0)),
                wall_clock_ms: limits
                    .wall_clock_ms
                    .map(|limit| limit.saturating_sub(wall_clock_ms)),
            },
            accounting: Some(BudgetAccounting {
                status: if state.missing > 0 || state.unpriced > 0 {
                    AccountingStatus::Unavailable
                } else {
                    AccountingStatus::Reported
                },
                missing_requests: state.missing,
                unpriced_requests: state.unpriced,
                known_cost_usd: state.cost_usd,
            }),
            exceeded: state.exceeded,
        }
    }
}

impl RunBudget for SessionBudget {
    fn set_limits(&self, limits: BudgetLimits) {
        let mut state = self.0.state();
        state.limits = limits;
        state.exceeded = None;
    }

    fn arm(&self, on_expire: Box<dyn FnOnce() + Send + Sync>) -> OnDrop {
        let Some(limit) = self.0.state().limits.max_wall_clock_ms else {
            return OnDrop::none();
        };
        let inner = Arc::clone(&self.0);
        let timer = fl_base::task::spawn(
            "run budget",
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(limit)).await;
                inner.state().exceeded.get_or_insert(BudgetKind::WallClock);
                on_expire();
            }),
        );
        OnDrop::new(Box::new(move || timer.abort()))
    }

    fn add(&self, usage: &Usage, price: Option<&UsagePrice>) -> BudgetView {
        let price = price.or(self.0.price.as_ref());
        if let Some(parent) = &self.0.parent {
            parent.add(usage, price);
        }
        let cost = price.and_then(|price| price(usage));
        let mut state = self.0.state();
        match cost {
            Some(cost) => state.cost_usd = Some(state.cost_usd.unwrap_or(0.0) + cost),
            None if usage.input + usage.output > 0 => state.unpriced += 1,
            None => {}
        }
        state.usage = Usage {
            input: state.usage.input.saturating_add(usage.input),
            output: state.usage.output.saturating_add(usage.output),
            cached: state.usage.cached.saturating_add(usage.cached),
            ..Usage::default()
        };
        self.0.view(&state)
    }

    fn unavailable(&self) -> BudgetView {
        if let Some(parent) = &self.0.parent {
            parent.unavailable();
        }
        let mut state = self.0.state();
        state.missing += 1;
        self.0.view(&state)
    }

    fn restore(&self, view: &BudgetView) {
        let accounting = view.accounting;
        let mut state = self.0.state();
        state.usage = Usage {
            input: view.spent.tokens,
            ..Usage::default()
        };
        state.cost_usd = accounting
            .and_then(|accounting| accounting.known_cost_usd)
            .or(view.spent.cost_usd);
        state.missing = accounting.map_or(0, |accounting| accounting.missing_requests);
        state.unpriced = accounting.map_or_else(
            || u64::from(view.spent.cost_usd.is_none() && view.spent.tokens > 0),
            |accounting| accounting.unpriced_requests,
        );
    }

    fn exhausted(&self) -> Option<BudgetKind> {
        let mut state = self.0.state();
        if state.exceeded.is_none() {
            let BudgetView { limits, spent, .. } = self.0.view(&state);
            state.exceeded = if limits.tokens.is_some_and(|limit| spent.tokens >= limit) {
                Some(BudgetKind::Tokens)
            } else if limits
                .cost_usd
                .zip(state.cost_usd)
                .is_some_and(|(limit, cost)| cost >= limit)
            {
                Some(BudgetKind::Cost)
            } else if limits
                .wall_clock_ms
                .is_some_and(|limit| spent.wall_clock_ms >= limit)
            {
                Some(BudgetKind::WallClock)
            } else {
                None
            };
        }
        state.exceeded
    }

    fn reason(&self, kind: BudgetKind) -> String {
        let BudgetView { limits, spent, .. } = self.view();
        let minutes = |ms: u64| to_fixed(ms as f64 / 60_000.0, 1);
        let dollars = |value: Option<f64>| to_fixed(value.unwrap_or(0.0), 2);
        let (label, amounts) = match kind {
            BudgetKind::Tokens => (
                "token limit",
                format!("{} of {} tokens", spent.tokens, limits.tokens.unwrap_or(0)),
            ),
            BudgetKind::Cost => (
                "cost limit",
                format!(
                    "${} of ${}",
                    dollars(spent.cost_usd),
                    dollars(limits.cost_usd)
                ),
            ),
            BudgetKind::WallClock => (
                "time limit",
                format!(
                    "{} of {} min",
                    minutes(spent.wall_clock_ms),
                    minutes(limits.wall_clock_ms.unwrap_or(0))
                ),
            ),
        };
        format!("Run stopped: {label} reached ({amounts}).")
    }

    fn has_limits(&self) -> bool {
        self.0.state().limits != BudgetLimits::default()
    }

    fn view(&self) -> BudgetView {
        self.0.view(&self.0.state())
    }
}
