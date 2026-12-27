//! One run of a watch.

use std::sync::Arc;
use std::time::Duration;

use fl_atlas::lines::{Journal, LedgerKey, Scout, WatchRecord};
use fl_base::{Abort, BoxFuture, Result, time};
use fl_proto_services::lines::{LinesDecision, LinesJournalKind, LinesTrust, LinesWatchResult};

use crate::check::check;
use crate::line::Line;
use crate::lock;
use crate::scout::{Assignment, CEILING, Findings, investigate};
use crate::wake::Wake;
use crate::watches::RECONCILE;

/// Longest time of a check, whatever its own limit says.
const CHECK_LIMIT: Duration = Duration::from_secs(10 * 60);

impl Line {
    fn change_watch(&self, id: &str, change: impl FnOnce(&mut WatchRecord)) {
        let mut book = lock(&self.book);
        if let Some(watch) = book.watches.iter_mut().find(|watch| watch.id == id) {
            change(watch);
        }
    }

    /// Runs a watch now, or when the person's rest ends. `body` is the event that started it. The
    /// same watch never runs twice at a time.
    pub fn start_watch(
        self: &Arc<Self>,
        watch: WatchRecord,
        due: i64,
        body: Option<String>,
    ) -> BoxFuture<'static, Result<()>> {
        let line = self.clone();
        Box::pin(async move {
            let rests = watch.respect_rest && line.home.here().resting();
            let paused = line.paused();
            let abort = Abort::new();
            let id = watch.watch.id.clone();
            let kind = match id.as_str() {
                RECONCILE => LinesJournalKind::Reconcile,
                _ => LinesJournalKind::Watch,
            };
            let (entry_id, saving) = {
                let mut book = lock(&line.book);
                if book.scouts.contains_key(&id) {
                    return Ok(());
                }
                let now = time::now_iso();
                if let Some(watch) = book.watches.iter_mut().find(|watch| watch.id == id) {
                    match rests {
                        true => {
                            watch.pending_at = Some(time::iso(due));
                            watch.event_body = body.clone();
                        }
                        false => {
                            watch.watch.last_run_at = Some(now);
                            // Pending until the run has ended, so that a restart runs it again.
                            watch.pending_at = (!paused).then(|| time::iso(due));
                            watch.event_body = body.clone().filter(|_| !paused);
                            if paused {
                                watch.watch.last_result = Some(LinesWatchResult::Skipped);
                            }
                        }
                    }
                }
                if rests {
                    (None, book.save(&[LedgerKey::Watches]))
                } else {
                    let title = watch.watch.title.as_str();
                    let mut row = Journal::new(kind, title, kind.as_str(), LinesDecision::Woke);
                    row.watch_id = Some(id.clone());
                    if paused {
                        row.entry.decision = LinesDecision::Skipped;
                        row.entry.reason = "paused".to_owned();
                    }
                    let entry = book.entry(row)?.entry.id;
                    if !paused {
                        let scout = Scout {
                            title: title.to_owned(),
                            abort: abort.clone(),
                        };
                        book.scouts.insert(id.clone(), scout);
                    }
                    let saving = book.save(&[LedgerKey::Watches, LedgerKey::Journal]);
                    ((!paused).then_some(entry), saving)
                }
            };
            let Some(entry_id) = entry_id else {
                return saving.await;
            };
            let signal = Abort::any(&[abort, line.signal.clone()]).with_timeout(CEILING);
            let title = watch.watch.title.clone();
            let found = match saving.await {
                Ok(()) => line.look_into(watch, due, body, &signal).await,
                Err(error) => Err(error),
            };
            let report = line.end_watch(&id, &entry_id, due, found).await?;
            let Some(report) = report else { return Ok(()) };
            let thread_id = {
                let book = lock(&line.book);
                let mut open = book.open();
                open.find(|thread| thread.watch_id.as_ref() == Some(&id))
                    .map(|thread| thread.id.clone())
            };
            let trust = match kind {
                LinesJournalKind::Reconcile => LinesTrust::Peer,
                _ => LinesTrust::Relay,
            };
            let wake = Wake {
                thread_id,
                ..Wake::new(kind, title, trust, entry_id.clone(), report)
            };
            line.woken(wake, Some(due), Some(entry_id)).await
        })
    }

    /// Runs the check and the scout. Nothing when the check says that there is no need.
    async fn look_into(
        self: &Arc<Self>,
        watch: WatchRecord,
        due: i64,
        body: Option<String>,
        signal: &Abort,
    ) -> Result<Option<Findings>> {
        let output = match &watch.watch.check {
            Some(input) => {
                let output = check(input, &signal.with_timeout(CHECK_LIMIT)).await;
                let Some(output) = output.ok().flatten() else {
                    return Ok(None);
                };
                output
            }
            None => String::new(),
        };
        let parts = [output, body.unwrap_or_default()];
        let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        let task = Assignment {
            nightly: watch.watch.id == RECONCILE,
            watch,
            due,
            input: parts.join("\n"),
        };
        investigate(self, task, signal).await.map(Some)
    }

    /// Notes what came of a run and gives its report.
    async fn end_watch(
        &self,
        id: &str,
        entry_id: &str,
        due: i64,
        found: Result<Option<Findings>>,
    ) -> Result<Option<String>> {
        let now = time::now_iso();
        let (result, decision) = match &found {
            Ok(None) => (LinesWatchResult::Skipped, LinesDecision::Skipped),
            Ok(Some(found)) if found.report.is_some() => {
                (LinesWatchResult::Reported, LinesDecision::Woke)
            }
            Ok(Some(found)) if !found.failed => (LinesWatchResult::Silent, LinesDecision::Silent),
            _ => (LinesWatchResult::Failed, LinesDecision::Failed),
        };
        // Cut off by the end of the process: what was due stays due.
        let cut = self.signal.is_aborted();
        self.change_watch(id, |watch| {
            if cut {
                return;
            }
            watch.pending_at = None;
            watch.event_body = None;
            watch.watch.last_result = Some(result);
            match result {
                LinesWatchResult::Skipped => {}
                LinesWatchResult::Failed => watch.failures += 1,
                LinesWatchResult::Silent => {
                    watch.failures = 0;
                    watch.watch.empty_runs += 1;
                }
                LinesWatchResult::Reported => {
                    watch.failures = 0;
                    watch.watch.empty_runs = 0;
                    watch.last_report_at = Some(now.clone());
                }
            }
        });
        let saving = {
            let mut book = lock(&self.book);
            if let Some(entry) = book.entry_mut(entry_id) {
                entry.entry.decision = decision;
                match &found {
                    Ok(None) => entry.entry.reason = "check".to_owned(),
                    Ok(Some(found)) => {
                        entry.entry.cost_usd = Some(found.cost);
                        entry.cost_at = Some(now);
                    }
                    Err(_) => {}
                }
            }
            book.scouts.shift_remove(id);
            if id == RECONCILE && !cut {
                let night = book.channels.schedule.entry(RECONCILE.to_owned());
                *night.or_default() = time::local_date(due);
            }
            book.save(&[LedgerKey::Watches, LedgerKey::Journal, LedgerKey::Channels])
        };
        saving.await?;
        Ok(found.ok().flatten().and_then(|found| found.report))
    }
}
