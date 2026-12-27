//! Checks GitHub for what the webhooks would have said.

use std::sync::Arc;

use fl_base::{Result, time};
use fl_proto_services::lines::LinesTaskState;
use serde::de::DeserializeOwned;

use crate::http::{Call, RATE_LIMITED, Until, transient};
use crate::hub::Hub;
use crate::lock;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// shortcut: a feed is followed this many pages; more news than that in one poll waits.
const PAGES: usize = 10;

/// What a conditional read brought, and the tag to keep once all of it is handled.
pub(crate) struct Feed<T> {
    pub rows: T,
    tag: Option<(String, String)>,
}

pub(crate) fn number(url: Option<&str>) -> Option<i64> {
    url?.rsplit('/').next()?.parse().ok()
}

/// Keeps the first failure; a rate limit ends the whole poll at once.
pub(crate) fn note(failed: &mut Result<()>, done: Result<()>) -> Result<()> {
    match done {
        Err(error) if error.code == RATE_LIMITED => Err(error),
        Err(error) if transient(&error) && failed.is_ok() => {
            *failed = Err(error);
            Ok(())
        }
        _ => Ok(()),
    }
}

impl Hub {
    pub(crate) async fn cycle(self: &Arc<Self>) -> Result<()> {
        let home = self.home()?;
        if self.app.slug().is_none() || home.paused() || self.app.api.paused() {
            return Ok(());
        }
        let done = self.look().await;
        *lock(&self.failed) = done.as_ref().err().map(|error| error.message.clone());
        if let Err(error) = done
            && error.code == RATE_LIMITED
        {
            // Wait at least five minutes, longer when GitHub says so.
            let until = error.detail::<Until>().map_or(0, |u| u.0);
            self.app
                .api
                .pause_until(until.max(time::now_ms() + 5 * MINUTE));
        }
        self.app
            .store
            .data()
            .seen
            .retain(|_, at| time::now_ms() - *at <= 7 * DAY);
        self.forget()?;
        self.app.store.save().await
    }

    async fn look(self: &Arc<Self>) -> Result<()> {
        if time::now_ms() - self.app.store.data().refreshed_at > 10 * MINUTE {
            self.app.refresh().await?;
        }
        let mut failed = Ok(());
        for (repo, owner) in self.owners(true).await? {
            if owner.line.paused() {
                continue;
            }
            // One repository that fails does not hold up the others.
            match self.repo(&repo).await {
                Err(error) if error.code == RATE_LIMITED => return Err(error),
                done => failed = failed.and(done),
            }
        }
        self.poll_cards().await.and(failed)
    }

    /// Drops the binds of tasks long settled or gone, and comment records nothing has touched.
    fn forget(&self) -> Result<()> {
        // Every line's ledger: a hand-off moves a task to another line and leaves its bind behind.
        let mut tasks = std::collections::HashMap::new();
        for line in self.home()?.lines() {
            for task in &lock(&line.book).tasks {
                let key = format!("{}/{}", task.project, task.session_id);
                tasks.insert(key, (task.state, task.updated_at.clone()));
            }
        }
        let now = time::now_ms();
        let mut data = self.app.store.data();
        data.binds.retain(|key, _| {
            let Some((state, updated)) = tasks.get(key) else {
                return false;
            };
            let live = matches!(
                state,
                LinesTaskState::Queued
                    | LinesTaskState::Running
                    | LinesTaskState::WaitingAnswer
                    | LinesTaskState::WaitingApproval
            );
            live || time::parse_iso(updated).is_none_or(|at| now - at <= 7 * DAY)
        });
        data.comments
            .retain(|_, record| now - *record.updated_at.get_or_insert(now) <= 90 * DAY);
        Ok(())
    }

    /// One conditional GET: an unchanged answer (304) costs nothing and is nothing.
    pub(crate) async fn feed<T: DeserializeOwned>(
        &self,
        repo: &str,
        name: &str,
        path: &str,
    ) -> Result<Option<Feed<T>>> {
        let key = format!("{repo}:{name}");
        let known = self.app.store.data().etags.get(&key).cloned();
        let etag = known
            .as_deref()
            .and_then(|known| known.strip_prefix(path)?.strip_prefix(' '))
            .map(str::to_owned);
        let call = Call {
            etag,
            ..Call::default()
        };
        let reply = self.request("GET", repo, path, call).await?;
        let Some(rows) = reply.json()? else {
            return Ok(None);
        };
        let tag = reply.etag.map(|etag| (key, format!("{path} {etag}")));
        Ok(Some(Feed { rows, tag }))
    }

    pub(crate) fn keep<T>(&self, feed: Feed<T>) {
        if let Some((key, tag)) = feed.tag {
            self.app.store.data().etags.insert(key, tag);
        }
    }

    /// A conditional list followed over its pages. Only a list of one page can be tagged: an
    /// unchanged first page says nothing about the next.
    pub(crate) async fn pages<T: DeserializeOwned>(
        &self,
        repo: &str,
        name: &str,
        path: &str,
    ) -> Result<Option<Feed<Vec<T>>>> {
        let Some(mut feed) = self.feed::<Vec<T>>(repo, name, path).await? else {
            return Ok(None);
        };
        let mut full = feed.rows.len() >= 100;
        if full {
            feed.tag = None;
            self.app
                .store
                .data()
                .etags
                .shift_remove(&format!("{repo}:{name}"));
        }
        for page in 2..=PAGES {
            if !full {
                break;
            }
            let more: Vec<T> = self.list(repo, &format!("{path}&page={page}")).await?;
            full = more.len() >= 100;
            feed.rows.extend(more);
        }
        Ok(Some(feed))
    }

    /// The newest creation time handled per feed; a feed starts from now, never from history.
    pub(crate) fn cursor(&self, repo: &str, name: &str) -> String {
        let key = format!("{repo}:{name}");
        let mut data = self.app.store.data();
        data.cursors
            .entry(key)
            .or_insert_with(time::now_iso)
            .clone()
    }

    pub(crate) fn advance(&self, repo: &str, name: &str, at: &str) {
        let mut data = self.app.store.data();
        let cursor = data.cursors.entry(format!("{repo}:{name}")).or_default();
        if at > cursor.as_str() {
            *cursor = at.to_owned();
        }
    }
}
