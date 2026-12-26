//! The limits of a run in tokens, money and time.

use fl_events::run_result::BudgetKind;
use fl_events::{BudgetView, Usage, UsagePrice};
use serde::{Deserialize, Serialize};

use crate::OnDrop;

/// Reason of a run that its time limit stopped, as text and as error code.
pub const BUDGET_ABORT: &str = "budget";

/// Limits of a run; an absent one does not apply.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_wall_clock_ms: Option<u64>,
}

/// What a run spent. The loop asks `exhausted` before every request; a subagent also adds what it
/// spends to the budget of its parent.
pub trait RunBudget: Send + Sync {
    /// Replaces the limits and forgets that one was reached.
    fn set_limits(&self, limits: BudgetLimits);

    /// Calls `on_expire` when the time is up, unless the handle is dropped before.
    fn arm(&self, on_expire: Box<dyn FnOnce() + Send + Sync>) -> OnDrop;

    /// Adds a receipt. `price` is that of the model that answered when it is not the usual one.
    fn add(&self, usage: &Usage, price: Option<&UsagePrice>) -> BudgetView;

    /// Counts a request without a receipt: what it cost is unknown.
    fn unavailable(&self) -> BudgetView;

    /// Continues from saved totals; the time starts afresh.
    fn restore(&self, view: &BudgetView);

    /// The limit that is used up.
    fn exhausted(&self) -> Option<BudgetKind>;

    /// The text for the summary of a run that this limit stopped.
    fn reason(&self, kind: BudgetKind) -> String;

    fn has_limits(&self) -> bool;

    fn view(&self) -> BudgetView;

    /// `reason` of the limit that is used up.
    fn stop_reason(&self) -> Option<String> {
        self.exhausted().map(|kind| self.reason(kind))
    }
}
