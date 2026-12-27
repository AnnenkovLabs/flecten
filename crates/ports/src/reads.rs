//! What the model has seen of files, so that it never overwrites what it does not know.

use fl_base::BoxFuture;
use fl_proto::str_enum;

/// Whether the model knows the current contents of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadState {
    Current,
    /// Never read in this session.
    Unread,
    /// Changed since the model read it.
    Changed,
}

str_enum!(ExternalChange { Modified = "modified", Deleted = "deleted" });

/// A file somebody else changed after the model read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalFileChange {
    pub path: String,
    pub status: ExternalChange,
}

/// Lines `start..=end` of a file, counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShownRange<'a> {
    pub path: &'a str,
    pub start: usize,
    pub end: usize,
}

/// Files a session read, by absolute path. A subagent has its own and may see that of its parent.
pub trait ReadTracker: Send + Sync {
    /// Remembers a file as the model now knows it.
    fn record(&self, path: &str, content: &str);

    /// Like `record` for a file the model saw a few lines of, such as around a search match: it
    /// may be changed, but it is not one the model was working on.
    fn record_glimpsed(&self, path: &str, content: &str) {
        self.record(path, content);
    }

    /// Remembers that the model changed a part of a file: it knows the whole new content only if it
    /// knew the whole old one.
    fn record_change(&self, path: &str, before: &str, after: &str) {
        if self.verify(path, before) == ReadState::Current {
            self.record(path, after);
        }
    }

    fn forget(&self, path: &str);

    fn clear(&self);

    /// Forgets which ranges and symbols were shown, as after a compaction removed them.
    fn clear_shown(&self);

    /// True the first time for a file of instructions.
    fn mark_instruction_seen(&self, path: &str) -> bool;

    /// Makes the next `mark_instruction_seen` the first one again: the model never got the file.
    fn forget_instruction(&self, _path: &str) {}

    /// Files read or written last, newest first.
    fn recent_paths(&self, limit: usize) -> Vec<String>;

    /// Finds outside changes; each is told once.
    fn detect_external_changes(&self, limit: usize) -> BoxFuture<'_, Vec<ExternalFileChange>>;

    fn was_read(&self, path: &str) -> bool;

    fn verify(&self, path: &str, content: &str) -> ReadState;

    /// Remembers a symbol; true when the same text was shown before.
    fn mark_symbol_shown(&self, range: ShownRange<'_>, body: &str) -> bool;

    /// Whether this range was shown with the file as it is now.
    fn was_range_shown(&self, range: ShownRange<'_>, content: &str) -> bool;

    fn mark_range_shown(&self, range: ShownRange<'_>, content: &str);
}
