//! What a run really did, read from its tool events.

use std::collections::{HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

use fl_base::json::stringify;
use fl_events::EventKind;
use fl_events::tool::{ToolCall, ToolResult, mutated_paths};
use indexmap::IndexSet;

/// Bookkeeping about the work. Ticking a box again is not an answer to an objection.
const BOOKKEEPING: [&str; 5] = ["todo", "done", "criterion", "context", "memory"];
const FILE_TOOLS: [&str; 5] = [
    "edit",
    "write",
    "apply_patch",
    "notebook_edit",
    "batch_exec",
];
const SHELL_TOOLS: [&str; 2] = ["bash", "terminal"];
const RECENT_COMMANDS: usize = 8;

/// The work of a run.
#[derive(Debug, Default)]
pub struct WorkTrace {
    seen: HashSet<u64>,
    files: IndexSet<String>,
    commands: VecDeque<(ToolCall, ToolResult)>,
    worked: bool,
}

impl WorkTrace {
    pub fn observe(&mut self, event: &EventKind) {
        let EventKind::ToolFinished { call, result } = event else {
            return;
        };
        let name = call.name.as_str();
        // The same call with the same outcome teaches nobody anything new.
        if !BOOKKEEPING.contains(&name) && self.seen.insert(fingerprint(call, result)) {
            self.worked = true;
        }
        if result.ok && FILE_TOOLS.contains(&name) {
            self.files.extend(mutated_paths(call, result));
        }
        if SHELL_TOOLS.contains(&name) {
            if self.commands.len() == RECENT_COMMANDS {
                self.commands.pop_front();
            }
            self.commands.push_back((call.clone(), (**result).clone()));
        }
    }

    /// Whether anything new happened since the last call of `expect_answer`.
    pub fn worked(&self) -> bool {
        self.worked
    }

    pub fn expect_answer(&mut self) {
        self.worked = false;
    }

    /// Files the run changed, in the order of their first change.
    pub fn files(&self) -> &IndexSet<String> {
        &self.files
    }

    /// The last commands with their results.
    pub fn commands(&self) -> &VecDeque<(ToolCall, ToolResult)> {
        &self.commands
    }
}

fn fingerprint(call: &ToolCall, result: &ToolResult) -> u64 {
    let mut hasher = DefaultHasher::new();
    (
        &call.name,
        stringify(&call.args),
        &result.output,
        &result.error,
    )
        .hash(&mut hasher);
    hasher.finish()
}
