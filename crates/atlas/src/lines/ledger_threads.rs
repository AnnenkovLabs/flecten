//! The threads of a line: what is owed, by whom and since when.

use fl_base::json::JsonObject;
use fl_base::{Error, Result, time, utf16};
use fl_proto_services::lines::{LinesSourceKind, LinesThread, LinesThreadStatus};
use serde_json::Value;

use super::files::Saving;
use super::ledger::{Ledger, LedgerKey};
use super::records::{typed, value};
use super::time::DAY;

const NEW_THREAD: [&str; 5] = ["title", "description", "status", "waitingOn", "source"];
const THREAD_KEYS: [&str; 15] = [
    "id",
    "title",
    "description",
    "notes",
    "status",
    "waitingOn",
    "blocked",
    "blockedBy",
    "due",
    "wakeAt",
    "source",
    "task",
    "watchId",
    "handedFrom",
    "github",
];

/// Whether a thread still waits for something.
pub fn is_open(thread: &LinesThread) -> bool {
    !matches!(
        thread.status,
        LinesThreadStatus::Done | LinesThreadStatus::Cancelled
    )
}

/// Threads as the model reads them.
pub fn compact(threads: &[LinesThread]) -> String {
    let lines: Vec<_> = threads
        .iter()
        .map(|t| {
            let blocked = match t.blocked_by.is_empty() {
                true => t.blocked.to_string(),
                false => t.blocked_by.join(", "),
            };
            format!(
                "- {}: {} ({}, waiting on {}, due {}, blocked: {blocked})",
                t.id,
                t.title,
                t.status.as_str(),
                t.waiting_on.map_or("nobody", |on| on.as_str()),
                t.due.as_deref().unwrap_or("none"),
            )
        })
        .collect();
    match lines.is_empty() {
        true => "None.".to_owned(),
        false => lines.join("\n"),
    }
}

pub(super) fn thread_row(value: Value) -> Result<LinesThread> {
    LinesThread::parse(value).map_err(|issue| Error::invalid(issue.to_string()))
}

impl Ledger {
    /// A thread by id.
    pub fn thread(&self, id: &str) -> Result<&LinesThread> {
        self.threads
            .iter()
            .find(|thread| thread.id == id)
            .ok_or_else(|| Error::invalid(format!("Unknown thread: {id}")))
    }

    fn cycle(&self, id: &str, blocked_by: &[String], known: &[String]) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        let mut waiting: Vec<(&str, bool)> = blocked_by
            .iter()
            .rev()
            .map(|key| (key.as_str(), !known.contains(key)))
            .collect();
        while let Some((key, named_now)) = waiting.pop() {
            if key == id {
                return Err(Error::invalid(
                    "A thread cannot block itself, even indirectly.",
                ));
            }
            if !seen.insert(key) {
                continue;
            }
            match self.thread(key) {
                Ok(thread) => {
                    waiting.extend(
                        thread
                            .blocked_by
                            .iter()
                            .rev()
                            .map(|key| (key.as_str(), false)),
                    );
                }
                // An archived or handed-off blocker stays listed; only a new name must exist.
                Err(error) if named_now => return Err(error),
                Err(_) => {}
            }
        }
        Ok(())
    }

    /// Creates a thread or changes the fields that `raw` names. `person` says that the person asked.
    pub fn upsert(
        &mut self,
        raw: Value,
        person: bool,
        check_quote: bool,
    ) -> Result<(LinesThread, Saving)> {
        let Value::Object(mut patch) = raw else {
            return Err(Error::invalid("A thread change is an object"));
        };
        patch.retain(|key, _| THREAD_KEYS.contains(&key.as_str()));
        let id = patch
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid("A thread needs an id"))?
            .to_owned();
        let at = self.threads.iter().position(|thread| thread.id == id);
        let previous = at.map(|at| self.threads[at].clone());
        if previous.is_none() {
            let missing: Vec<_> = NEW_THREAD
                .into_iter()
                .filter(|key| !patch.contains_key(*key))
                .collect();
            if !missing.is_empty() {
                return Err(Error::invalid(format!(
                    "A new thread needs {}.",
                    missing.join(", ")
                )));
            }
        }
        let mut data = match &previous {
            Some(thread) => typed::<JsonObject>(value(thread)?)?,
            None => JsonObject::new(),
        };
        data.extend(patch);
        // An empty date clears it.
        for key in ["due", "wakeAt"] {
            if data
                .get(key)
                .is_some_and(|date| date == "" || date.is_null())
            {
                data.shift_remove(key);
            }
        }
        let now = time::now_iso();
        let created = previous
            .as_ref()
            .map_or_else(|| now.clone(), |t| t.created_at.clone());
        data.insert("createdAt".into(), created.into());
        data.insert("updatedAt".into(), now.into());
        let next = thread_row(Value::Object(data))?;
        let words = next.id.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        });
        if !words {
            return Err(Error::invalid(
                "Use lowercase words joined by hyphens for id.",
            ));
        }
        let known = previous.as_ref().map_or(&[][..], |t| &t.blocked_by);
        self.cycle(&next.id, &next.blocked_by, known)?;
        let source = &next.source;
        let cited = matches!(source.kind, LinesSourceKind::Message | LinesSourceKind::Say);
        if check_quote && cited && previous.as_ref().is_none_or(|t| t.source != *source) {
            let quote = source.quote.as_str();
            let matches = self.journal.iter().any(|entry| match source.kind {
                LinesSourceKind::Message => {
                    entry.origin.is_some()
                        && entry
                            .text
                            .as_deref()
                            .is_some_and(|text| text.contains(quote))
                }
                _ => entry.says.iter().any(|say| say.args.text.contains(quote)),
            });
            if quote.is_empty() || !matches {
                return Err(Error::invalid(
                    "The quote is not in the conversation. Copy the exact words.",
                ));
            }
        }
        match at {
            Some(at) => self.threads[at] = next.clone(),
            None => {
                let asked = matches!(
                    source.kind,
                    LinesSourceKind::Task | LinesSourceKind::Message
                );
                self.threads.push(next.clone());
                if person && asked {
                    self.channels.requested.push(next.id.clone());
                }
            }
        }
        let saving = self.save(&[LedgerKey::Threads, LedgerKey::Channels]);
        Ok((next, saving))
    }

    /// Ends a thread and notes why. `status` is done or cancelled.
    pub fn close(&mut self, id: &str, status: LinesThreadStatus, reason: &str) -> Result<Saving> {
        let thread = self
            .threads
            .iter_mut()
            .find(|thread| thread.id == id)
            .ok_or_else(|| Error::invalid(format!("Unknown thread: {id}")))?;
        thread.status = status;
        thread.updated_at = time::now_iso();
        let day = time::local_date(time::now_ms());
        let notes = format!("{}\n- {day}: {reason}", thread.notes);
        thread.notes = utf16::tail(&notes, 6000).to_owned();
        Ok(self.save(&[LedgerKey::Threads]))
    }

    /// Moves threads closed for more than a week to the archive.
    pub fn archive(&mut self) -> Result<Saving> {
        let now = time::now_ms();
        let old = |thread: &LinesThread| {
            !is_open(thread)
                && time::parse_iso(&thread.updated_at).is_some_and(|at| now - at > 7 * DAY)
        };
        let expired: Vec<_> = self.threads.iter().filter(|t| old(t)).cloned().collect();
        if expired.is_empty() {
            return Ok(Box::pin(std::future::ready(Ok(()))));
        }
        let name = "threads-archive.jsonl";
        let mut rows = self.files.rows(name)?;
        for thread in &expired {
            rows.push(value(thread)?);
        }
        let archived = self.files.log(name, &rows);
        let gone = |id: &str| expired.iter().any(|thread| thread.id == id);
        self.threads.retain(|thread| !gone(&thread.id));
        self.channels.requested.retain(|id| !gone(id));
        let saved = self.save(&[LedgerKey::Threads, LedgerKey::Channels]);
        Ok(Box::pin(async move {
            archived.await?;
            saved.await
        }))
    }
}
