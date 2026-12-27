//! What happens by the clock, and when the person comes back.

use std::sync::Arc;

use fl_atlas::lines::{DAY, LedgerKey, compact, local_timestamp};
use fl_base::{BoxFuture, Result, time};
use fl_proto_services::lines::{
    LinesDecision, LinesDevice, LinesJournalKind, LinesThread, LinesTrust, LinesWaitingOn,
};
use fl_proto_services::lines_activity::{LinesActionBatch, LinesActionKind};

use crate::awareness::wake_on_error;
use crate::line::Line;
use crate::lock;
use crate::runtime::LinesRuntime;
use crate::snoozes::Moment;
use crate::wake::Wake;
use crate::watches::RECONCILE;

fn thread_wake(thread: &LinesThread, reason: &str, key: String) -> Wake {
    Wake {
        reason: Some(reason.to_owned()),
        thread_id: Some(thread.id.clone()),
        ..Wake::new(
            LinesJournalKind::Thread,
            thread.title.as_str(),
            LinesTrust::Peer,
            key,
            format!("{}\n{}", thread.description, thread.notes),
        )
    }
}

impl Line {
    pub(crate) async fn tick(self: &Arc<Self>, now: i64, daily: bool) -> Result<()> {
        if daily {
            let archived = lock(&self.book).archive()?;
            tokio::try_join!(archived, self.clean_notes())?;
        }
        if self.paused() {
            return Ok(());
        }
        self.run_owed(now, false).await?;
        self.fire_snoozes(now, Moment::default()).await?;
        let resting = self.home.here().resting();
        let waits = lock(&self.book)
            .digest
            .iter()
            .any(|item| item.call_id.is_some());
        if !resting && waits {
            self.deliver_on_return().await?;
        }
        self.tick_threads(now).await?;
        let date = time::local_date(now);
        if let Some(clock) = self.home.settings().digest_time
            && let Some(due) = self.once("digest", &date, &clock, now)
        {
            self.background(self.clone().digest(Some(due)));
        }
        // Marked done by the run itself, so a restart in the middle runs it again.
        if let Some(due) = self.unmarked(RECONCILE, &date, "03:30", now) {
            self.background(self.reconcile(due));
        }
        if !resting && let Some(due) = self.once("stale", &date, "15:00", now) {
            self.wake_stale(&date, now, due);
        }
        self.tick_watches(now).await?;
        let saving = lock(&self.book).save(&[LedgerKey::Channels]);
        saving.await
    }

    /// The time `clock` of today when it has come and nothing was done for it yet.
    fn once(&self, key: &str, date: &str, clock: &str, now: i64) -> Option<i64> {
        let due = self.unmarked(key, date, clock, now)?;
        let mut book = lock(&self.book);
        let schedule = &mut book.channels.schedule;
        schedule.insert(key.to_owned(), date.to_owned());
        Some(due)
    }

    /// The same without marking it as done.
    fn unmarked(&self, key: &str, date: &str, clock: &str, now: i64) -> Option<i64> {
        let due = local_timestamp(&format!("{date}T{clock}")).filter(|due| *due <= now)?;
        let done = lock(&self.book).channels.schedule.get(key).cloned();
        (done.as_deref() != Some(date)).then_some(due)
    }

    /// Wakes the line for threads that are due, and for those it wanted to look at again.
    async fn tick_threads(self: &Arc<Self>, now: i64) -> Result<()> {
        let mut wakes = Vec::new();
        let saving = {
            let mut book = lock(&self.book);
            let open: Vec<LinesThread> = book.open().cloned().collect();
            let mut checked = false;
            for thread in open {
                let owed = thread.waiting_on == Some(LinesWaitingOn::Lines);
                if let Some(due) = thread.due.as_ref().filter(|_| owed)
                    && let Some(at) = local_timestamp(due).filter(|at| *at <= now)
                {
                    let told = book.journal.iter().any(|entry| {
                        entry.thread_id.as_ref() == Some(&thread.id)
                            && entry.due.as_ref() == Some(due)
                            && entry.decision != LinesDecision::Skipped
                    });
                    if !told {
                        let key = format!("due:{}:{due}", thread.id);
                        wakes.push((thread_wake(&thread, "thread due", key), at));
                    }
                }
                if let Some(wake_at) = &thread.wake_at
                    && let Some(at) = local_timestamp(wake_at).filter(|at| *at <= now)
                {
                    let key = format!("check:{}:{wake_at}", thread.id);
                    wakes.push((thread_wake(&thread, "thread check", key), at));
                    if let Some(row) = book.threads.iter_mut().find(|row| row.id == thread.id) {
                        row.wake_at = None;
                        checked = true;
                    }
                }
            }
            checked.then(|| book.save(&[LedgerKey::Threads]))
        };
        for (wake, at) in wakes {
            self.background(self.woken(wake, Some(at), None));
        }
        match saving {
            Some(saving) => saving.await,
            None => Ok(()),
        }
    }

    /// Wakes the line for threads that nobody touched for three days.
    fn wake_stale(self: &Arc<Self>, date: &str, now: i64, due: i64) {
        let updated = |thread: &LinesThread| time::parse_iso(&thread.updated_at).unwrap_or(now);
        let mut old: Vec<LinesThread> = lock(&self.book)
            .open()
            .filter(|thread| now - updated(thread) >= 3 * DAY)
            .cloned()
            .collect();
        if old.is_empty() {
            return;
        }
        old.sort_by_key(updated);
        let wake = Wake::new(
            LinesJournalKind::Stale,
            "system",
            LinesTrust::Peer,
            format!("stale:{date}"),
            compact(&old),
        );
        self.background(self.woken(wake, Some(due), None));
    }
}

impl LinesRuntime {
    pub(crate) async fn tick(self: Arc<Self>) -> Result<()> {
        let now = time::now_ms();
        let today = time::local_date(now);
        let daily = {
            let mut last = lock(&self.last_day);
            std::mem::replace(&mut *last, today.clone()) != today
        };
        let saving = {
            let mut presence = self.presence();
            match daily {
                true => presence.learn(),
                false => {
                    presence.refresh();
                    presence.save()
                }
            }
        };
        saving.await?;
        self.sync_plugins().await?;
        for line in self.lines() {
            line.tick(now, daily).await?;
        }
        self.changed();
        Ok(())
    }

    /// The person is there, at `device`; `written` when they sent a message.
    pub fn activity(
        self: &Arc<Self>,
        device: LinesDevice,
        written: bool,
    ) -> BoxFuture<'static, Result<()>> {
        let home = self.clone();
        Box::pin(async move {
            let (back, saving) = home.presence().record(device, written);
            saving.await?;
            home.changed();
            let moment = Moment {
                desk: device == LinesDevice::Desktop,
                back: back.digest,
            };
            let lines = home.lines();
            for line in &lines {
                line.fire_snoozes(time::now_ms(), moment).await?;
            }
            if !back.returned {
                return Ok(());
            }
            let digests = back.digest && home.settings().digest_time.is_none();
            for line in lines {
                line.deliver_on_return().await?;
                if digests {
                    line.background(line.clone().digest(None));
                }
            }
            Ok(())
        })
    }

    /// Takes what the person just did. A press means that they are there; an error may wake a line.
    pub fn observe(self: &Arc<Self>, batch: LinesActionBatch) -> BoxFuture<'static, Result<()>> {
        let home = self.clone();
        Box::pin(async move {
            if !home.settings().awareness {
                home.awareness().clear();
                return Ok(());
            }
            home.awareness().add(&batch);
            let pressed = batch
                .actions
                .iter()
                .any(|action| action.kind == LinesActionKind::Press);
            for action in batch.actions {
                if action.kind == LinesActionKind::Error {
                    let wake = wake_on_error(home.clone(), batch.device, action);
                    home.background(Box::pin(wake));
                }
            }
            match pressed {
                true => home.activity(batch.device, false).await,
                false => Ok(()),
            }
        })
    }
}
