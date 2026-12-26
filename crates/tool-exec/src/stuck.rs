//! Finds a run that is stuck and tells the model harder each time.

use std::collections::VecDeque;

use fl_base::hash::sha256;
use fl_base::prompt;
use fl_base::strings::fill;
use fl_events::{ToolCall, ToolResult};
use fl_ports::StuckKind;

use crate::repeat::CommandRepeatTracker;

const MAX_STATES_PER_FILE: usize = 12;
const MAX_TRACKED_FILES: usize = 64;

/// A stuck run and what the model is told about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StuckDetection {
    pub kind: StuckKind,
    pub notice: String,
    /// The run has to end.
    pub abort: bool,
}

/// The repeats of `CommandRepeatTracker`, and edits that bring a file back to an earlier state.
/// From the second detection on, or at once for calls and edits that undo each other, the notice
/// also asks for a new hypothesis.
#[derive(Default)]
pub struct StuckDetector {
    repeats: CommandRepeatTracker,
    /// Hashes of the contents each file had, by path, the file changed last at the end.
    states: VecDeque<(String, VecDeque<[u8; 32]>)>,
    has_detected: bool,
}

impl StuckDetector {
    pub fn new(repeats: CommandRepeatTracker) -> Self {
        Self {
            repeats,
            ..Self::default()
        }
    }

    /// Takes a finished call; the calls of a run come in order.
    pub fn observe(&mut self, call: &ToolCall, result: &ToolResult) -> Option<StuckDetection> {
        let hit = self.repeats.observe(call, result)?;
        Some(self.escalate(hit.kind, hit.notice, hit.abort))
    }

    /// Takes the content that a file has after an edit.
    pub fn observe_file_state(&mut self, path: &str, content: &[u8]) -> Option<StuckDetection> {
        let path = path.replace('\\', "/");
        let known = self.states.iter().position(|(name, _)| *name == path);
        let mut history = known
            .and_then(|index| self.states.remove(index))
            .map(|(_, history)| history)
            .unwrap_or_default();
        let state = sha256(content);
        let was_here = history.contains(&state) && history.back() != Some(&state);
        if history.back() != Some(&state) {
            history.push_back(state);
        }
        if history.len() > MAX_STATES_PER_FILE {
            history.pop_front();
        }
        self.states.push_back((path.clone(), history));
        if self.states.len() > MAX_TRACKED_FILES {
            self.states.pop_front();
        }
        was_here.then(|| {
            let notice =
                fill(&prompt!("loop/edit-ping-pong.md", trim), &[("path", &path)]).into_owned();
            self.escalate(StuckKind::EditPingPong, notice, false)
        })
    }

    fn escalate(&mut self, kind: StuckKind, mut notice: String, abort: bool) -> StuckDetection {
        let is_severe = matches!(kind, StuckKind::OscillatingCycle | StuckKind::EditPingPong);
        if self.has_detected || is_severe {
            notice.push_str("\n\n");
            notice.push_str(&prompt!("loop/stuck-fresh-hypothesis.md", trim));
        }
        self.has_detected = true;
        StuckDetection {
            kind,
            notice,
            abort,
        }
    }
}
