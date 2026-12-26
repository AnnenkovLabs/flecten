//! Starts what is due: entries whose time has come and chats that background commands wake.

use std::collections::HashSet;

use fl_base::{Result, task};
use fl_proto_services::schedule::ScheduleEntry;

use super::edit::{missed, planned};
use super::service::ScheduleService;

/// So late that nobody waits for it any more: a week.
const STALE_MS: i64 = 7 * 86_400_000;

impl ScheduleService {
    pub(super) fn kick(&self) {
        let Some(this) = self.this.upgrade() else {
            return;
        };
        let work = async move {
            if let Err(error) = this.tick().await {
                this.report(&error);
            }
        };
        task::spawn("schedules", Box::pin(work));
    }

    /// Starts what is due. Runs go on after it resolves; see `idle`.
    pub async fn tick(&self) -> Result<()> {
        let Ok(_ticking) = self.ticking.try_lock() else {
            // The one that goes on is enough.
            drop(self.ticking.lock().await);
            return Ok(());
        };
        self.start_due().await
    }

    /// Resolves when the runs started so far have ended.
    pub async fn idle(&self) {
        drop(self.ticking.lock().await);
        let runs = std::mem::take(&mut self.state().runs);
        futures_util::future::join_all(runs).await;
    }

    /// The entries whose time has come, without those that nobody waits for any more.
    async fn due(&self, now: i64) -> Result<(Vec<ScheduleEntry>, HashSet<String>)> {
        let mut entries = self.store.list().await?;
        let state = self.state();
        let time = |entry: &ScheduleEntry| planned(entry).filter(|_| entry.enabled);
        entries.retain(|entry| {
            let due = state.forced.contains(&entry.id) || time(entry).is_some_and(|at| at <= now);
            due && !state.running.contains(&entry.id) && state.ready(&entry.id, now)
        });
        let stale = |entry: &&ScheduleEntry| {
            let late = planned(entry).is_some_and(|at| now - at >= STALE_MS);
            late && !state.forced.contains(&entry.id)
        };
        let late = entries
            .iter()
            .filter(stale)
            .map(|entry| entry.id.clone())
            .collect();
        Ok((entries, late))
    }

    async fn start_due(&self) -> Result<()> {
        let now = self.now();
        let (mut due, late) = self.due(now).await?;
        let waking = self.inbox.chats();
        let nothing = due.is_empty() && waking.is_empty();
        if self.is_closed() || nothing || !(self.options.trusted)() {
            return Ok(());
        }
        due.retain(|entry| !late.contains(&entry.id));
        if !late.is_empty() {
            self.change(Box::new(move |entries| {
                let moved = entries
                    .into_iter()
                    .map(|entry| match late.contains(&entry.id) {
                        true => missed(entry, now),
                        false => Ok(entry),
                    });
                moved.collect()
            }))
            .await?;
        }
        let (fresh, own): (Vec<_>, Vec<_>) = due.into_iter().partition(|entry| entry.new_chat);
        for entry in fresh {
            let chat = self.fresh_chat(&entry.id);
            self.launch(chat, vec![entry], Vec::new());
        }
        let mut chats: Vec<String> = Vec::new();
        for chat in own.iter().map(|entry| entry.chat.clone()).chain(waking) {
            if !chats.contains(&chat) {
                chats.push(chat);
            }
        }
        for chat in chats {
            let free = {
                let state = self.state();
                !state.sending.contains(&chat) && state.ready(&chat, now)
            };
            if !free || self.options.pool.running(&chat) {
                continue;
            }
            let entries: Vec<_> = own
                .iter()
                .filter(|entry| entry.chat == chat)
                .cloned()
                .collect();
            if entries.is_empty() && !self.inbox.due(&chat, now) {
                continue;
            }
            if self.exists(&chat) {
                let news = self.inbox.take(&chat, now);
                self.launch(chat, entries, news);
            } else {
                self.forget(&chat).await?;
            }
        }
        Ok(())
    }
}
