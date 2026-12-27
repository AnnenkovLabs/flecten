//! Turns a line starts on its own: the first words and the digest.

use std::sync::Arc;

use fl_atlas::lines::{DAY, Ledger, LedgerKey, compact, local_timestamp, render};
use fl_base::{BoxFuture, Result, prompt, time};
use fl_events::EventKind;
use fl_proto_services::lines::{LinesDecision, LinesJournalKind, LinesThread};

use crate::line::Line;
use crate::lock;

/// The open threads as the model reads them.
pub(crate) fn open_threads(book: &Ledger) -> String {
    let open: Vec<LinesThread> = book.open().cloned().collect();
    compact(&open)
}

impl Line {
    /// Introduces the line in a chat where nobody has said anything yet.
    pub(crate) fn greet(self: Arc<Self>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            let met = |line: &Line| {
                let book = lock(&line.book);
                book.current.is_some()
                    || book.journal.iter().any(|entry| {
                        entry.origin.is_some() || entry.kind == LinesJournalKind::FirstRun
                    })
            };
            if self.paused() || met(&self) {
                return Ok(());
            }
            let events = self.home.options.logs.read(&self.session_id).await?;
            let started = events
                .iter()
                .any(|event| matches!(event.event.kind, EventKind::SessionStarted(_)));
            // The person may have written meanwhile.
            if started || met(&self) {
                return Ok(());
            }
            let prompt = prompt!("lines/first-run.md", trim).to_string();
            let first = self.internal(LinesJournalKind::FirstRun, "first run", prompt, None);
            first.await.map(|_| ())
        })
    }

    /// Tells what was held back, and what is due within a week.
    pub(crate) fn digest(self: Arc<Self>, due: Option<i64>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            if self.paused() {
                return Ok(());
            }
            let (items, soon, open) = {
                let book = lock(&self.book);
                let now = time::now_ms();
                let soon = book.open().any(|thread| {
                    let due = thread.due.as_deref().and_then(local_timestamp);
                    due.is_some_and(|due| due >= now && due <= now + 7 * DAY)
                });
                let open = open_threads(&book);
                (book.digest.clone(), soon, open)
            };
            if items.is_empty() && !soon {
                return Ok(());
            }
            let body: Vec<_> = items
                .iter()
                .map(|record| {
                    let item = &record.item;
                    let at = time::parse_iso(&item.at).unwrap_or_default();
                    let at = time::local_date_time(at);
                    format!("- {at} {}: {}", item.source, item.text)
                })
                .collect();
            let text = render(
                &prompt!("lines/digest.md"),
                &[
                    ("time", &time::local_date_time(time::now_ms())),
                    (
                        "items",
                        &format!("{}\n\n## Open threads\n{open}", body.join("\n")),
                    ),
                ],
            );
            let told = self
                .internal(LinesJournalKind::Digest, "digest", text, due)
                .await;
            let saving = {
                let mut book = lock(&self.book);
                // Items leave only when told, so neither an error nor a restart loses one.
                let unread = [LinesDecision::Failed, LinesDecision::Skipped];
                if told.as_ref().is_ok_and(|end| !unread.contains(end)) {
                    book.digest.retain(|item| !items.contains(item));
                }
                book.save(&[LedgerKey::Digest])
            };
            saving.await?;
            told.map(|_| ())
        })
    }
}
