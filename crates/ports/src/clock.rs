//! The time of a run.

use std::sync::Arc;

use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

use crate::BudgetLimits;

str_enum!(
    /// A sprint aims at its time and keeps working past it; standard time stops the run.
    PaceMode { Standard = "standard", Sprint = "sprint" }
);

/// How fast a task should go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Pace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<PaceMode>,
    /// A target for a sprint and a limit at the standard pace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
}

/// Where a run stands in its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockView {
    pub mode: PaceMode,
    pub elapsed_ms: u64,
    /// Until the target or the stop; `None` without either.
    pub left_ms: Option<u64>,
    /// How late a sprint is.
    pub over_ms: Option<u64>,
}

/// One monotonic clock for a run. A Worker assignment keeps it through reviews and recovery.
pub trait RunClock: Send + Sync {
    fn view(&self) -> ClockView;

    /// Time until the runtime ends the work; `None` when it never does.
    fn stop_ms(&self) -> Option<u64>;

    /// `base` with the stop of the clock as its wall-clock limit where that is sooner.
    fn limits(&self, base: BudgetLimits) -> BudgetLimits;

    /// The clock of a subagent: the same pace, target and stop.
    fn child(&self) -> Arc<dyn RunClock>;

    /// What the time asks of the model; `None` without a target and a stop.
    fn brief(&self) -> Option<String>;

    /// One step less effort in a sprint, out of the levels the model has; all levels when `None`.
    fn effort(
        &self,
        base: Option<ReasoningEffort>,
        levels: Option<&[ReasoningEffort]>,
    ) -> Option<ReasoningEffort>;

    /// The line of time a user message starts with.
    fn stamp(&self) -> String;

    fn mode(&self) -> PaceMode {
        self.view().mode
    }
}
