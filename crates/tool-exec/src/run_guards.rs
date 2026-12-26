//! Watches the finished calls of a run and adds advice to their results.

use std::path::Path;
use std::sync::Arc;

use fl_base::{BoxFuture, fs, task};
use fl_events::tool::mutated_paths;
use fl_events::{EventKind, ToolCall, ToolResult};
use fl_ports::{EventSink, StuckKind, ToolRegistry};

use crate::paths::absolute;
use crate::reflection::StepReflectionTracker;
use crate::repeat::CommandRepeatTracker;
use crate::results::add_notice;
use crate::stuck::{StuckDetection, StuckDetector};

const FILE_TOOLS: [&str; 5] = [
    "edit",
    "write",
    "apply_patch",
    "notebook_edit",
    "batch_exec",
];
const MAX_STATE_BYTES: u64 = 1_000_000;
const MAX_STATE_FILES: usize = 4;
/// Identical polls in a row that count as stuck where a Talker watches its Worker.
const WATCHED_POLL_THRESHOLD: usize = 3;

/// Told after every call whether the run is stuck, and how.
pub type OnStuck = Arc<dyn Fn(Option<StuckKind>) + Send + Sync>;

/// The detectors of one run. Their notices only extend the newest result, so earlier messages and
/// the prompt cache stay as they are.
pub struct RunGuards {
    cwd: Arc<Path>,
    emit: EventSink,
    on_stuck: Option<OnStuck>,
    stuck: StuckDetector,
    reflection: Option<StepReflectionTracker>,
    fatal: Option<String>,
}

impl RunGuards {
    /// `step_reflection` adds the reminders after streaks of failures or searches.
    pub fn new(
        cwd: Arc<Path>,
        tools: &dyn ToolRegistry,
        step_reflection: bool,
        on_stuck: Option<OnStuck>,
        emit: EventSink,
    ) -> Self {
        let repeats = match &on_stuck {
            Some(_) => CommandRepeatTracker::new(WATCHED_POLL_THRESHOLD),
            None => CommandRepeatTracker::default(),
        };
        let reflection = step_reflection.then(|| {
            StepReflectionTracker::new(tools.specs().iter().any(|spec| spec.name == "batch_exec"))
        });
        Self {
            cwd,
            emit,
            on_stuck,
            stuck: StuckDetector::new(repeats),
            reflection,
            fatal: None,
        }
    }

    /// Why the run has to end, once the same failure went on for too long.
    pub fn fatal_stuck(&self) -> Option<&str> {
        self.fatal.as_deref()
    }

    /// Takes a finished call and gives its result back with the notices for it. The calls of a run
    /// come in order.
    pub fn observe<'a>(
        &'a mut self,
        call: &'a ToolCall,
        mut result: ToolResult,
    ) -> BoxFuture<'a, ToolResult> {
        Box::pin(async move {
            let stuck = match self.stuck.observe(call, &result) {
                Some(stuck) => Some(stuck),
                None => self.file_state(call, &result).await,
            };
            if let Some(stuck) = &stuck {
                (self.emit)(EventKind::GuardStuck);
                if stuck.abort {
                    self.fatal = Some(format!(
                        "Stopped repeated failing {} loop after repeated identical errors.",
                        call.name
                    ));
                }
            }
            if let Some(tell) = &self.on_stuck {
                tell(stuck.as_ref().map(|stuck| stuck.kind));
            }
            let reflection = self
                .reflection
                .as_mut()
                .and_then(|tracker| tracker.observe(call, &result));
            for notice in stuck
                .map(|stuck| stuck.notice)
                .into_iter()
                .chain(reflection)
            {
                add_notice(&mut result, &notice);
            }
            result
        })
    }

    /// Whether an edit brought a file back to a state it had before.
    async fn file_state(&mut self, call: &ToolCall, result: &ToolResult) -> Option<StuckDetection> {
        if !result.ok || !FILE_TOOLS.contains(&call.name.as_str()) {
            return None;
        }
        for path in mutated_paths(call, result)
            .into_iter()
            .take(MAX_STATE_FILES)
        {
            let file = absolute(&self.cwd, &path);
            let content = task::blocking(
                "edited file state",
                Box::new(move || {
                    let is_file = std::fs::metadata(&file).is_ok_and(|info| info.is_file());
                    is_file
                        .then(|| fs::read_bounded(&file, MAX_STATE_BYTES))
                        .transpose()
                }),
            );
            // A file that was deleted or cannot be read has no state to compare.
            let Ok(Some(content)) = content.await else {
                continue;
            };
            let stuck = self.stuck.observe_file_state(&path, &content);
            if stuck.is_some() {
                return stuck;
            }
        }
        None
    }
}
