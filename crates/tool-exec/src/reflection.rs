//! Short reminders after a streak of failures or of searches.

use fl_base::prompt;
use fl_base::strings::fill;
use fl_events::{ToolCall, ToolResult};

const ERROR_THRESHOLD: usize = 2;
const EXPLORE_THRESHOLD: usize = 8;
/// Calls to stay quiet after a reminder, so one rough patch yields one.
const COOLDOWN_CALLS: usize = 4;

/// Asks the model to name the cause of failures in a row, or to put a long search into one script.
#[derive(Default)]
pub struct StepReflectionTracker {
    batch_exec_available: bool,
    failed_tools: Vec<String>,
    explored: usize,
    cooldown: usize,
}

impl StepReflectionTracker {
    /// Searches are only worth a word where `batch_exec` can combine them.
    pub fn new(batch_exec_available: bool) -> Self {
        Self {
            batch_exec_available,
            ..Self::default()
        }
    }

    /// Takes a finished call; the calls of a run come in order.
    pub fn observe(&mut self, call: &ToolCall, result: &ToolResult) -> Option<String> {
        self.cooldown = self.cooldown.saturating_sub(1);
        let explores = matches!(
            call.name.as_str(),
            "read" | "media_read" | "grep" | "glob" | "lsp"
        );
        if !explores {
            self.explored = 0;
        }
        if !result.ok {
            self.failed_tools.push(call.name.clone());
            let count = self.failed_tools.len();
            if count < ERROR_THRESHOLD || self.cooldown > 0 {
                return None;
            }
            self.cooldown = COOLDOWN_CALLS;
            let mut tools: Vec<&str> = Vec::new();
            for tool in &self.failed_tools[count.saturating_sub(4)..] {
                if !tools.contains(&tool.as_str()) {
                    tools.push(tool);
                }
            }
            return Some(
                fill(
                    &prompt!("loop/step-reflection-errors.md", trim),
                    &[("count", &count.to_string()), ("tools", &tools.join(", "))],
                )
                .into_owned(),
            );
        }
        self.failed_tools.clear();
        if !explores {
            return None;
        }
        self.explored += 1;
        let is_due = self.explored.is_multiple_of(EXPLORE_THRESHOLD);
        if !self.batch_exec_available || self.cooldown > 0 || !is_due {
            return None;
        }
        self.cooldown = COOLDOWN_CALLS;
        Some(
            fill(
                &prompt!("loop/step-reflection-explore.md", trim),
                &[("count", &self.explored.to_string())],
            )
            .into_owned(),
        )
    }
}
