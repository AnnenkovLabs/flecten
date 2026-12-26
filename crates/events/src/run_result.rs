//! How a run ended and what it was allowed to spend.

use fl_base::json::js_f64_opt;
use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

use crate::number::{count, opt_count};
use crate::usage::Usage;

str_enum!(RunStopReason {
    Done = "done", End = "end", Stopped = "stopped", Error = "error", MaxTurns = "max_turns",
    Budget = "budget",
});
str_enum!(BudgetKind { Tokens = "tokens", Cost = "cost", WallClock = "wall_clock" });
str_enum!(
    #[derive(Default)]
    AccountingStatus { Reported = "reported", #[default] Unavailable = "unavailable" }
);

/// Amounts of a budget; an absent one has no limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetAmounts {
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "js_f64_opt")]
    pub cost_usd: Option<f64>,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub wall_clock_ms: Option<u64>,
}

/// What a run spent. The cost is absent while a request has no known price.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BudgetSpent {
    #[serde(deserialize_with = "count")]
    pub tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "js_f64_opt")]
    pub cost_usd: Option<f64>,
    #[serde(deserialize_with = "count")]
    pub wall_clock_ms: u64,
}

/// How much of the spending the providers reported.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BudgetAccounting {
    pub status: AccountingStatus,
    #[serde(deserialize_with = "count")]
    pub missing_requests: u64,
    #[serde(deserialize_with = "count")]
    pub unpriced_requests: u64,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "js_f64_opt")]
    pub known_cost_usd: Option<f64>,
}

/// Limits of one run, what it spent and what is left; `exceeded` names the limit that stopped it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BudgetView {
    pub limits: BudgetAmounts,
    pub spent: BudgetSpent,
    pub remaining: BudgetAmounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting: Option<BudgetAccounting>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exceeded: Option<BudgetKind>,
}

/// The end of one run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub session_id: String,
    pub pass: bool,
    pub stop_reason: RunStopReason,
    pub summary: String,
    #[serde(deserialize_with = "count")]
    pub turns: u64,
    pub usage: Usage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget: Option<BudgetView>,
}
