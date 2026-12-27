//! What a read that nobody asked for yet may leave in the read tracker.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::BoxFuture;
use fl_ports::{ExternalFileChange, ReadState, ReadTracker, ShownRange};

/// Passes everything on to the tracker of the session and can take it back. Until the model gets
/// the result, it must not count as having seen the file.
pub(super) struct TentativeReads {
    session: Arc<dyn ReadTracker>,
    marks: Mutex<Marks>,
}

#[derive(Default)]
struct Marks {
    state: MarkState,
    /// Files whose content the model did not know.
    files: Vec<String>,
    /// Files of instructions that this read shows first.
    instructions: Vec<String>,
    /// Whether ranges or symbols count as shown because of this read.
    shown: bool,
}

#[derive(Default, PartialEq, Eq)]
enum MarkState {
    #[default]
    Open,
    Kept,
    Discarded,
}

impl TentativeReads {
    pub fn new(session: Arc<dyn ReadTracker>) -> Self {
        Self {
            session,
            marks: Mutex::default(),
        }
    }

    /// The model gets the result, so its marks stand.
    pub fn keep(&self) {
        self.marks().state = MarkState::Kept;
    }

    /// Takes the marks back unless they are kept. A read that still runs leaves none after this.
    pub fn discard(&self) {
        let mut marks = self.marks();
        if marks.state != MarkState::Open {
            return;
        }
        marks.state = MarkState::Discarded;
        for path in marks.files.drain(..) {
            self.session.forget(&path);
        }
        for path in marks.instructions.drain(..) {
            self.session.forget_instruction(&path);
        }
        if marks.shown {
            // There is no way to forget one range; showing another one again does no harm.
            self.session.clear_shown();
        }
    }

    fn marks(&self) -> MutexGuard<'_, Marks> {
        self.marks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The marks as long as they count for something.
    fn live(&self) -> Option<MutexGuard<'_, Marks>> {
        Some(self.marks()).filter(|marks| marks.state != MarkState::Discarded)
    }
}

impl ReadTracker for TentativeReads {
    fn record(&self, path: &str, content: &str) {
        if let Some(mut marks) = self.live() {
            if self.session.verify(path, content) != ReadState::Current {
                marks.files.push(path.to_owned());
            }
            self.session.record(path, content);
        }
    }

    fn record_glimpsed(&self, path: &str, content: &str) {
        if let Some(mut marks) = self.live() {
            if self.session.verify(path, content) != ReadState::Current {
                marks.files.push(path.to_owned());
            }
            self.session.record_glimpsed(path, content);
        }
    }

    fn record_change(&self, path: &str, before: &str, after: &str) {
        self.session.record_change(path, before, after);
    }

    fn forget(&self, path: &str) {
        self.session.forget(path);
    }

    fn clear(&self) {
        self.session.clear();
    }

    fn clear_shown(&self) {
        self.session.clear_shown();
    }

    fn mark_instruction_seen(&self, path: &str) -> bool {
        let Some(mut marks) = self.live() else {
            return false;
        };
        let is_first = self.session.mark_instruction_seen(path);
        if is_first {
            marks.instructions.push(path.to_owned());
        }
        is_first
    }

    fn forget_instruction(&self, path: &str) {
        self.session.forget_instruction(path);
    }

    fn recent_paths(&self, limit: usize) -> Vec<String> {
        self.session.recent_paths(limit)
    }

    fn detect_external_changes(&self, limit: usize) -> BoxFuture<'_, Vec<ExternalFileChange>> {
        self.session.detect_external_changes(limit)
    }

    fn was_read(&self, path: &str) -> bool {
        self.session.was_read(path)
    }

    fn verify(&self, path: &str, content: &str) -> ReadState {
        self.session.verify(path, content)
    }

    fn mark_symbol_shown(&self, range: ShownRange<'_>, body: &str) -> bool {
        let Some(mut marks) = self.live() else {
            return false;
        };
        let was_shown = self.session.mark_symbol_shown(range, body);
        marks.shown |= !was_shown;
        was_shown
    }

    fn was_range_shown(&self, range: ShownRange<'_>, content: &str) -> bool {
        self.session.was_range_shown(range, content)
    }

    fn mark_range_shown(&self, range: ShownRange<'_>, content: &str) {
        if let Some(mut marks) = self.live() {
            marks.shown |= !self.session.was_range_shown(range, content);
            self.session.mark_range_shown(range, content);
        }
    }
}
