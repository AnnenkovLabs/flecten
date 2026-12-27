//! What the model has seen of files in this session, kept in memory only.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use fl_base::BoxFuture;
use fl_base::hash::sha256;
use fl_ports::{ExternalChange, ExternalFileChange, ReadState, ShownRange};

use crate::encoding::decode_file_bytes;

type Digest = [u8; 32];
type Stamp = (Option<SystemTime>, u64);
type Range = (String, usize, usize);

/// What was last told about a file that somebody else changed.
#[derive(Clone, Copy, PartialEq)]
enum Told {
    Deleted,
    Content(Digest),
}

#[derive(Default)]
struct State {
    hashes: HashMap<String, Digest>,
    stats: HashMap<String, Stamp>,
    paths: HashMap<String, String>,
    /// Keys, the last touched at the end.
    touched: Vec<String>,
    symbols: HashMap<Range, Digest>,
    ranges: HashMap<Range, Digest>,
    told: HashMap<String, Told>,
    instructions: HashSet<String>,
}

impl State {
    fn untouch(&mut self, key: &str) {
        self.touched.retain(|entry| entry != key);
    }

    fn clear_shown_of(&mut self, key: &str) {
        self.symbols.retain(|range, _| range.0 != key);
        self.ranges.retain(|range, _| range.0 != key);
    }
}

/// Paths that a case-insensitive file system holds as one file share a key.
fn key(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/").to_lowercase()
    } else if cfg!(target_os = "macos") {
        path.to_lowercase()
    } else {
        path.to_owned()
    }
}

fn range(at: ShownRange<'_>) -> Range {
    (key(at.path), at.start, at.end)
}

fn stamp(metadata: &std::fs::Metadata) -> Stamp {
    (metadata.modified().ok(), metadata.len())
}

/// The read tracker of one agent. Contents are compared as decoded text.
#[derive(Default)]
pub struct ReadTracker(Mutex<State>);

impl ReadTracker {
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn changes(&self, limit: usize) -> Vec<ExternalFileChange> {
        let mut changes = Vec::new();
        for path in fl_ports::ReadTracker::recent_paths(self, limit) {
            let key = key(&path);
            let Some(expected) = self.state().hashes.get(&key).copied() else {
                continue;
            };
            let current = match tokio::fs::metadata(&path).await {
                Ok(metadata) => stamp(&metadata),
                Err(error) => {
                    let gone =
                        matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory);
                    if gone && self.state().told.insert(key, Told::Deleted) != Some(Told::Deleted) {
                        changes.push(ExternalFileChange {
                            path,
                            status: ExternalChange::Deleted,
                        });
                    }
                    continue;
                }
            };
            if self.state().stats.get(&key) == Some(&current) {
                continue;
            }
            let Ok(bytes) = tokio::fs::read(&path).await else {
                continue;
            };
            let hash = sha256(decode_file_bytes(&bytes).text.as_bytes());
            let mut state = self.state();
            state.stats.insert(key.clone(), current);
            if hash != expected && state.told.get(&key) != Some(&Told::Content(hash)) {
                state.told.insert(key, Told::Content(hash));
                changes.push(ExternalFileChange {
                    path,
                    status: ExternalChange::Modified,
                });
            }
        }
        changes
    }

    /// Takes the content as known and gives the key of the file.
    fn note(&self, path: &str, content: &str) -> String {
        let key = key(path);
        let hash = sha256(content.as_bytes());
        let current = std::fs::metadata(path).ok().map(|data| stamp(&data));
        let mut state = self.state();
        if state
            .hashes
            .insert(key.clone(), hash)
            .is_some_and(|old| old != hash)
        {
            state.clear_shown_of(&key);
        }
        state.paths.insert(key.clone(), path.to_owned());
        match current {
            Some(current) => state.stats.insert(key.clone(), current),
            None => state.stats.remove(&key),
        };
        state.told.remove(&key);
        key
    }
}

impl fl_ports::ReadTracker for ReadTracker {
    fn record(&self, path: &str, content: &str) {
        let key = self.note(path, content);
        let mut state = self.state();
        state.untouch(&key);
        state.touched.push(key);
    }

    fn record_glimpsed(&self, path: &str, content: &str) {
        self.note(path, content);
    }

    fn record_change(&self, path: &str, before: &str, after: &str) {
        if self.verify(path, before) == ReadState::Current {
            return self.record(path, after);
        }
        let key = key(path);
        let mut state = self.state();
        state.paths.insert(key.clone(), path.to_owned());
        // An outside change that was already told is not told again because of this one.
        let told = Told::Content(sha256(before.as_bytes()));
        if state.told.get(&key) == Some(&told) {
            let now = Told::Content(sha256(after.as_bytes()));
            state.told.insert(key.clone(), now);
        }
        state.untouch(&key);
        state.touched.push(key);
    }

    fn forget(&self, path: &str) {
        let key = key(path);
        let mut state = self.state();
        state.hashes.remove(&key);
        state.stats.remove(&key);
        state.paths.remove(&key);
        state.told.remove(&key);
        state.untouch(&key);
        state.clear_shown_of(&key);
    }

    fn clear(&self) {
        *self.state() = State::default();
    }

    fn clear_shown(&self) {
        let mut state = self.state();
        state.ranges.clear();
        state.symbols.clear();
        // The instructions of a subfolder left the history with the reads that carried them.
        state.instructions.clear();
    }

    fn mark_instruction_seen(&self, path: &str) -> bool {
        self.state().instructions.insert(key(path))
    }

    fn forget_instruction(&self, path: &str) {
        self.state().instructions.remove(&key(path));
    }

    fn recent_paths(&self, limit: usize) -> Vec<String> {
        let state = self.state();
        state
            .touched
            .iter()
            .rev()
            .filter_map(|key| state.paths.get(key).cloned())
            .take(limit)
            .collect()
    }

    fn detect_external_changes(&self, limit: usize) -> BoxFuture<'_, Vec<ExternalFileChange>> {
        Box::pin(self.changes(limit))
    }

    fn was_read(&self, path: &str) -> bool {
        self.state().hashes.contains_key(&key(path))
    }

    fn verify(&self, path: &str, content: &str) -> ReadState {
        match self.state().hashes.get(&key(path)) {
            None => ReadState::Unread,
            Some(stored) if *stored == sha256(content.as_bytes()) => ReadState::Current,
            Some(_) => ReadState::Changed,
        }
    }

    fn mark_symbol_shown(&self, at: ShownRange<'_>, body: &str) -> bool {
        let hash = sha256(body.as_bytes());
        self.state().symbols.insert(range(at), hash) == Some(hash)
    }

    fn was_range_shown(&self, at: ShownRange<'_>, content: &str) -> bool {
        self.state().ranges.get(&range(at)) == Some(&sha256(content.as_bytes()))
    }

    fn mark_range_shown(&self, at: ShownRange<'_>, content: &str) {
        let hash = sha256(content.as_bytes());
        self.state().ranges.insert(range(at), hash);
    }
}
