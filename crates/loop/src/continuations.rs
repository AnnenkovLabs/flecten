//! How often a run goes on by itself after an answer that did not finish the work.

use fl_events::provider::StopReason;

const REPETITION_LIMIT: u32 = 1;
const PAGE_LIMIT: u32 = 3;
const GOAL_NO_PROGRESS_LIMIT: u32 = 3;
const PROTOCOL_STREAK_LIMIT: u32 = 3;
// shortcut: a fixed ceiling stops a finished model that never says so; look for new evidence
// between the reminders if long runs reach it.
const PROTOCOL_RUN_LIMIT: u32 = 12;

fn take(count: &mut u32, limit: u32) -> bool {
    let is_left = *count < limit;
    *count += u32::from(is_left);
    is_left
}

#[derive(Default)]
pub(crate) struct TurnContinuations {
    length: u32,
    empty: u32,
    page: u32,
    repetition: u32,
    protocol_streak: u32,
    protocol_total: u32,
    has_used_tools: bool,
    turns_without_progress: u32,
}

impl TurnContinuations {
    /// Work goes on, so all but the total of reminders starts anew.
    pub fn reset_for_tool_use(&mut self) {
        *self = Self {
            protocol_total: self.protocol_total,
            turns_without_progress: self.turns_without_progress,
            has_used_tools: true,
            ..Self::default()
        };
    }

    pub fn take_repetition(&mut self) -> bool {
        take(&mut self.repetition, REPETITION_LIMIT)
    }

    pub fn take_page_incomplete(&mut self) -> bool {
        take(&mut self.page, PAGE_LIMIT)
    }

    pub fn take_length(&mut self, stop: StopReason, limit: u32) -> bool {
        stop == StopReason::MaxTokens && take(&mut self.length, limit)
    }

    pub fn take_empty(&mut self, limit: u32) -> bool {
        take(&mut self.empty, limit)
    }

    /// Text without a tool call or a completion signal: remind, as long as that leads to work.
    pub fn take_protocol(&mut self) -> bool {
        if !self.has_used_tools || self.has_ignored_reminders() {
            return false;
        }
        self.protocol_streak += 1;
        self.protocol_total += 1;
        true
    }

    /// A run that ignored every reminder ends although its model never said that it is done.
    pub fn end_reason(&self) -> &'static str {
        if self.has_ignored_reminders() {
            "completion_missing"
        } else {
            "end"
        }
    }

    fn has_ignored_reminders(&self) -> bool {
        self.protocol_streak >= PROTOCOL_STREAK_LIMIT || self.protocol_total >= PROTOCOL_RUN_LIMIT
    }

    /// The goal changed its criteria.
    pub fn note_goal_continuation(&mut self) {
        self.turns_without_progress = 0;
    }

    /// Whether the goal stood still for too long.
    pub fn is_goal_stuck(&mut self, has_progressed: bool) -> bool {
        self.turns_without_progress = if has_progressed {
            0
        } else {
            self.turns_without_progress + 1
        };
        self.turns_without_progress >= GOAL_NO_PROGRESS_LIMIT
    }
}
