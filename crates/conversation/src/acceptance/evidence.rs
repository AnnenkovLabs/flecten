//! The tool results that a criterion can refer to.

use std::collections::VecDeque;

use fl_base::utf16;
use fl_events::{ToolCall, ToolResult};

// ponytail: the last 2,048 results of a task; read the tool log for earlier evidence once tasks of
// many hours need it.
const RESULTS: usize = 2048;
const OUTPUT_LIMIT: usize = 2000;
const SHOWN: usize = 6;

/// A successful call of the Worker.
#[derive(Debug)]
pub(super) struct Entry {
    raw_id: String,
    /// The id that the user and the journal see.
    pub shown_id: String,
    pub tool: String,
    /// The start of the output.
    pub output: String,
    revision: u64,
}

#[derive(Debug, Default)]
pub(super) struct Evidence(VecDeque<Entry>);

impl Evidence {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Reports and questions of the Worker itself prove nothing.
    pub fn note(&mut self, call: &ToolCall, shown_id: &str, result: &ToolResult, revision: u64) {
        if matches!(call.name.as_str(), "criterion" | "ask_talker") {
            return;
        }
        // A provider may use an id again. It means the newest result then; the ones before it keep the
        // id they are shown under.
        self.0.retain_mut(|entry| {
            if entry.raw_id == call.id {
                entry.raw_id.clone_from(&entry.shown_id);
            }
            entry.raw_id != call.id
        });
        if !result.ok {
            return;
        }
        if self.0.len() == RESULTS {
            self.0.pop_front();
        }
        self.0.push_back(Entry {
            raw_id: call.id.clone(),
            shown_id: shown_id.to_owned(),
            tool: call.name.clone(),
            output: utf16::head(&result.output, OUTPUT_LIMIT).to_owned(),
            revision,
        });
    }

    /// Results since the last direction, newest first.
    fn current(&self, revision: u64) -> impl Iterator<Item = &Entry> {
        let current = move |entry: &&Entry| entry.revision == revision;
        self.0.iter().rev().filter(current)
    }

    /// Looks up a call by its id; `latest` or the name of a tool gives the newest one.
    pub fn find(&self, reference: &str, revision: u64) -> Option<&Entry> {
        let by_id = |entry: &&Entry| entry.raw_id == reference || entry.shown_id == reference;
        if let Some(entry) = self.current(revision).find(by_id) {
            return Some(entry);
        }
        if matches!(reference, "latest" | "last") {
            return self.current(revision).next();
        }
        self.current(revision).find(|entry| entry.tool == reference)
    }

    /// The newest calls with the ids that the Worker knows.
    pub fn recent(&self, revision: u64) -> Vec<String> {
        self.current(revision)
            .take(SHOWN)
            .map(|entry| format!("{} (callId: {})", entry.tool, entry.raw_id))
            .collect()
    }
}
