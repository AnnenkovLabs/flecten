//! Planning of changes to the records: all of them against one state, before anything is written.

use std::collections::HashSet;

use fl_base::hash::new_id;
use fl_base::{Error, Result, time};
use fl_events::memory::{
    MemoryReconciliation, MemoryReconciliationResult, MemoryRecord, MemoryStatus, MemoryWrite,
};

use super::schema::{
    MEMORY_HISTORY_LIMIT, MEMORY_RECORD_LIMIT, MemoryFile, active_count, check_memory_write,
    check_target, moment,
};

const MAX_OPERATIONS: usize = 8;

/// The result of a plan, with the new content of the file unless nothing changed.
pub(super) struct Plan {
    pub file: Option<MemoryFile>,
    pub result: MemoryReconciliationResult,
}

/// Checks the operations of one call.
pub(super) fn is_valid(input: &mut MemoryReconciliation) -> bool {
    let (save, forget) = (&mut input.save, &input.forget);
    (1..=2 * MAX_OPERATIONS).contains(&(save.len() + forget.len()))
        && save.len().max(forget.len()) <= MAX_OPERATIONS
        && save
            .iter_mut()
            .all(|draft| check_memory_write(draft).is_ok())
        && forget
            .iter()
            .all(|target| check_target(&target.id, target.expected_revision).is_ok())
}

fn is_past(expires_at: Option<&str>, now: i64) -> bool {
    expires_at
        .and_then(moment)
        .is_some_and(|expires| expires <= now)
}

fn is_expired(record: &MemoryRecord, now: i64) -> bool {
    is_past(record.expires_at.as_deref(), now)
}

fn says_the_same(record: &MemoryRecord, draft: &MemoryWrite) -> bool {
    record.key == draft.key
        && record.kind == draft.kind
        && record.summary == draft.summary
        && record.content == draft.content
        && record.reason == draft.reason
        && record.cues == draft.cues
        && record.topics == draft.topics
        && record.applies_when == draft.applies_when
        && record.dictionary == draft.dictionary
        && record.priority == draft.priority
        && record.sources == draft.sources
        && record.expires_at == draft.expires_at
}

struct Records {
    file: MemoryFile,
    changed: bool,
    now: String,
}

impl Records {
    fn position(&self, key: &str) -> Option<usize> {
        self.file
            .records
            .iter()
            .position(|record| record.key == key)
    }

    fn replace(&mut self, index: usize, record: MemoryRecord) {
        let old = std::mem::replace(&mut self.file.records[index], record);
        self.file.history.push(old);
        self.changed = true;
    }

    fn forget(&mut self, index: usize) {
        let current = &self.file.records[index];
        let forgotten = MemoryRecord {
            status: MemoryStatus::Forgotten,
            revision: current.revision + 1,
            updated_at: self.now.clone(),
            ..current.clone()
        };
        self.replace(index, forgotten);
    }

    fn save(&mut self, draft: MemoryWrite) -> MemoryRecord {
        let index = self.position(&draft.key);
        let current = index.map(|index| &self.file.records[index]);
        let record = MemoryRecord {
            id: current.map_or_else(|| new_id("mem"), |record| record.id.clone()),
            revision: current.map_or(0, |record| record.revision) + 1,
            created_at: current
                .map_or(&self.now, |record| &record.created_at)
                .clone(),
            updated_at: self.now.clone(),
            status: MemoryStatus::Active,
            key: draft.key,
            kind: draft.kind,
            summary: draft.summary,
            content: draft.content,
            reason: draft.reason,
            cues: draft.cues,
            topics: draft.topics,
            applies_when: draft.applies_when,
            dictionary: draft.dictionary,
            priority: draft.priority,
            sources: draft.sources,
            expires_at: draft.expires_at,
        };
        if let Some(index) = index {
            self.replace(index, record.clone());
        } else {
            self.file.records.push(record.clone());
            self.changed = true;
        }
        record
    }

    /// Lets the oldest replaced versions go, so the file never stops taking changes.
    fn trim(&mut self) {
        while self.file.records.len() > MEMORY_RECORD_LIMIT {
            let gone = self.file.records.iter().enumerate();
            let oldest = gone
                .filter(|(_, record)| record.status == MemoryStatus::Forgotten)
                .min_by_key(|(_, record)| moment(&record.updated_at));
            let Some((index, _)) = oldest else { break };
            let record = self.file.records.remove(index);
            self.file.history.push(record);
        }
        let history = &mut self.file.history;
        history.drain(..history.len().saturating_sub(MEMORY_HISTORY_LIMIT));
    }
}

/// Plans every change of `input`, or fails without any.
pub(super) fn reconcile(
    file: &MemoryFile,
    input: MemoryReconciliation,
    max_records: usize,
) -> Result<Plan> {
    let mut keys = HashSet::new();
    let mut targets = HashSet::new();
    for draft in &input.save {
        if !keys.insert(draft.key.as_str()) {
            return Err(Error::invalid("Memory reconciliation repeats a key"));
        }
        let current = file.records.iter().find(|record| record.key == draft.key);
        targets.extend(current.map(|record| record.id.as_str()));
    }
    for target in &input.forget {
        if !targets.insert(&target.id) {
            return Err(Error::invalid("Memory reconciliation repeats a target"));
        }
    }
    let now = time::now_ms();
    let mut records = Records {
        file: file.clone(),
        changed: false,
        now: time::iso(now),
    };
    let mut result = MemoryReconciliationResult::default();
    for target in &input.forget {
        let index = file
            .records
            .iter()
            .position(|record| record.id == target.id);
        let index = index.ok_or_else(|| Error::invalid("Memory record not found"))?;
        let current = &file.records[index];
        if current.status == MemoryStatus::Active {
            if current.revision != target.expected_revision {
                return Err(conflict("forgetting"));
            }
            records.forget(index);
        }
        result.forgotten.push(records.file.records[index].clone());
    }
    for draft in input.save {
        if is_past(draft.expires_at.as_deref(), now) {
            return Err(Error::invalid(
                "expiresAt is already past; give a future time or omit it",
            ));
        }
        let current = records
            .position(&draft.key)
            .map(|index| &records.file.records[index]);
        // The same call again, as after a lost answer, changes nothing.
        if let Some(record) = current
            && record.status == MemoryStatus::Active
            && !is_expired(record, now)
            && says_the_same(record, &draft)
        {
            result.saved.push(record.clone());
            continue;
        }
        let expected = current.map(|record| record.revision);
        let given = draft.expected_revision.filter(|revision| *revision > 0);
        // Nobody can read the revision of a forgotten or expired record, so its key is free again.
        let free = given.is_none()
            && current.is_some_and(|record| {
                record.status != MemoryStatus::Active || is_expired(record, now)
            });
        if given != expected && !free {
            return Err(conflict("changing"));
        }
        result.saved.push(records.save(draft));
    }
    if active_count(&records.file.records) > max_records {
        for index in 0..records.file.records.len() {
            let record = &records.file.records[index];
            if record.status == MemoryStatus::Active && is_expired(record, now) {
                records.forget(index);
            }
        }
    }
    if active_count(&records.file.records) > max_records {
        return Err(Error::invalid(
            "Memory capacity reached; forget an obsolete record before adding another",
        ));
    }
    records.trim();
    Ok(Plan {
        file: records.changed.then_some(records.file),
        result,
    })
}

fn conflict(action: &str) -> Error {
    Error::invalid(format!(
        "Memory revision conflict; read the current record before {action} it"
    ))
}
