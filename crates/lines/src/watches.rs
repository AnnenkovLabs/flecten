//! The watches of a line: keeping them, and when each is due.

use std::path::PathBuf;
use std::sync::Arc;

use fl_atlas::lines::{
    Book, DAY, DigestRecord, IDENTIFIER_MAX, Journal, LedgerKey, MINUTE, WatchRecord, identifier,
    local_timestamp,
};
use fl_base::{BoxFuture, Error, Result, prompt, time};
use fl_ports::is_session_id;
use fl_proto_services::lines::{
    LinesDecision, LinesDigestItem, LinesJournalKind, LinesWatch, LinesWhen,
};
use fl_proto_services::lines_acts::LinesAct;
use serde_json::{Value, json};

use crate::line::Line;
use crate::lock;
use crate::notes::Notes;

/// The nightly run that is no watch of the person.
pub(crate) const RECONCILE: &str = "reconcile";
const EXPIRES: i64 = 14 * DAY;
/// Fields that the window and the model may set.
const FIELDS: [&str; 9] = [
    "id",
    "title",
    "instruction",
    "news",
    "until",
    "when",
    "respectRest",
    "enabled",
    "check",
];

/// Disables all watches and stops those that run; `remember` lets a later resume enable them again.
pub(crate) fn pause(book: &Book, remember: bool) -> BoxFuture<'static, Result<()>> {
    let mut guard = lock(book);
    let book = &mut *guard;
    for watch in &mut book.watches {
        if remember && watch.enabled && !book.channels.paused_watches.contains(&watch.id) {
            book.channels.paused_watches.push(watch.id.clone());
        }
        watch.enabled = false;
    }
    for scout in book.scouts.values() {
        scout.abort.cancel();
    }
    book.save(&[LedgerKey::Watches, LedgerKey::Channels])
}

/// When a watch has to run next, if its time has come before the end of today. A daily watch
/// also gets the last day of the past week that the computer slept through.
fn due_at(
    watch: &WatchRecord,
    now: i64,
    rest_end: impl Fn(usize) -> Option<String>,
) -> Option<i64> {
    if let Some(pending) = &watch.pending_at {
        return time::parse_iso(pending);
    }
    let last = watch.last_run_at.as_ref().unwrap_or(&watch.created_at);
    let last = time::parse_iso(last)?;
    match &watch.when {
        LinesWhen::Every { every } => {
            // A watch that finds nothing looks less often.
            let stretch = match watch.empty_runs {
                0 | 1 => 1,
                2 => 2,
                _ => 4,
            };
            Some(last + i64::from(every.minutes) * MINUTE * stretch)
        }
        LinesWhen::Daily { daily } => {
            let today = jiff::Timestamp::from_millisecond(now).ok()?;
            let today = today.to_zoned(jiff::tz::TimeZone::system()).date();
            let on = |back: i64| {
                let day = today.checked_sub(jiff::Span::new().days(back)).ok()?;
                let weekday = day.weekday().to_sunday_zero_offset() as u8;
                if !daily.days.contains(&weekday) {
                    return None;
                }
                let clock = match daily.time.as_str() {
                    "rest_end" => {
                        rest_end(usize::from(weekday)).unwrap_or_else(|| "09:00".to_owned())
                    }
                    time => time.to_owned(),
                };
                local_timestamp(&format!("{day}T{clock}"))
            };
            let at = (0..7).filter_map(on).find(|at| *at <= now)?;
            (last < at).then_some(at)
        }
        LinesWhen::Event { .. } => None,
    }
}

/// The watch that puts memory and threads in order at night.
fn nightly() -> Result<WatchRecord> {
    let watch = json!({
        "id": RECONCILE,
        "title": "Reconcile",
        "instruction": prompt!("lines/reconcile.md", trim),
        "news": "Memory and thread corrections",
        "when": { "event": RECONCILE },
        "respectRest": false,
        "createdAt": time::now_iso(),
    });
    fl_base::json::from_value(watch).map_err(|error| Error::internal(error.to_string()))
}

impl Line {
    /// The private notes of a watch.
    pub(crate) fn notes(&self, watch_id: &str) -> Notes {
        Notes::new(self.scouts_folder().join(watch_id))
    }

    fn scouts_folder(&self) -> PathBuf {
        lock(&self.book).files.root().join("scouts")
    }

    /// Deletes notes that are older than two weeks.
    pub(crate) async fn clean_notes(&self) -> Result<()> {
        Notes::clean_all(self.scouts_folder()).await
    }

    /// The watch with this id.
    pub fn watch(&self, id: &str) -> Result<WatchRecord> {
        let book = lock(&self.book);
        let watch = book.watches.iter().find(|watch| watch.id == id);
        watch
            .cloned()
            .ok_or_else(|| Error::invalid("Unknown watch."))
    }

    /// Creates a watch, or replaces what the window or the model may set of one, and gives its id.
    /// A `check` that is left out is removed.
    pub fn save_watch<'a>(self: &'a Arc<Self>, raw: Value) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let Value::Object(mut fields) = raw else {
                return Err(Error::invalid("A watch is an object."));
            };
            fields.retain(|key, value| FIELDS.contains(&key.as_str()) && !value.is_null());
            let (id, saving) = {
                let mut book = lock(&self.book);
                let title = fields.get("title").and_then(Value::as_str);
                let given = fields.get("id").and_then(Value::as_str);
                let id = match given {
                    Some(id) => id.to_owned(),
                    None => {
                        let known: Vec<_> = book.watches.iter().map(|w| w.id.as_str()).collect();
                        identifier(title.unwrap_or_default(), &known, IDENTIFIER_MAX)
                    }
                };
                if !is_session_id(&id) || id == RECONCILE {
                    return Err(Error::invalid("Invalid watch id."));
                }
                let at = book.watches.iter().position(|watch| watch.id == id);
                let mut next = match at {
                    Some(at) => json!(book.watches[at]),
                    None => json!({ "createdAt": time::now_iso() }),
                };
                if let Value::Object(next) = &mut next {
                    next.shift_remove("check");
                    next.extend(fields);
                    next.insert("id".into(), id.as_str().into());
                }
                LinesWatch::parse(next.clone())?;
                let next: WatchRecord = fl_base::json::read(next)?;
                match at {
                    Some(at) => book.watches[at] = next,
                    None => book.watches.push(next),
                }
                (id, book.save(&[LedgerKey::Watches]))
            };
            saving.await?;
            Ok(id)
        })
    }

    /// Deletes a watch and stops its run.
    pub fn remove_watch<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let saving = {
                let mut book = lock(&self.book);
                let at = book.watches.iter().position(|watch| watch.id == id);
                let at = at.ok_or_else(|| Error::invalid("Unknown watch."))?;
                if let Some(scout) = book.scouts.get(id) {
                    scout.abort.cancel();
                }
                book.watches.remove(at);
                book.save(&[LedgerKey::Watches])
            };
            saving.await
        })
    }

    /// Starts every watch whose time has come, and ends those that found nothing for two weeks.
    pub(crate) async fn tick_watches(self: &Arc<Self>, now: i64) -> Result<()> {
        let rests: Vec<_> = {
            let presence = self.home.presence();
            let days = presence.rhythm.days.iter();
            days.map(|day| day.rest_to.clone()).collect()
        };
        let rest_end = |day: usize| rests.get(day).cloned().flatten();
        let mut due = Vec::new();
        let mut expired = Vec::new();
        for watch in lock(&self.book)
            .watches
            .iter()
            .filter(|watch| watch.enabled)
        {
            let told = watch.last_report_at.as_ref().unwrap_or(&watch.created_at);
            if time::parse_iso(told).is_some_and(|told| now - told >= EXPIRES) {
                expired.push(watch.id.clone());
                continue;
            }
            if let Some(at) = due_at(watch, now, rest_end).filter(|at| *at <= now) {
                due.push((watch.clone(), at));
            }
        }
        for (watch, at) in due {
            let body = watch.event_body.clone();
            self.background(self.start_watch(watch, at, body));
        }
        if expired.is_empty() {
            return Ok(());
        }
        let saving = {
            let mut book = lock(&self.book);
            for id in expired {
                let Some(watch) = book.watches.iter_mut().find(|watch| watch.id == id) else {
                    continue;
                };
                watch.enabled = false;
                let title = watch.title.clone();
                let reason = "Paused after 14 days without news";
                let mut row = Journal::new(
                    LinesJournalKind::Watch,
                    title.as_str(),
                    reason,
                    LinesDecision::Skipped,
                );
                row.entry.act = Some(LinesAct::WatchExpired);
                row.watch_id = Some(id);
                book.entry(row)?;
                book.digest.push(DigestRecord {
                    item: LinesDigestItem {
                        at: time::now_iso(),
                        source: title,
                        text: reason.to_owned(),
                        act: Some(LinesAct::WatchExpired),
                    },
                    call_id: None,
                });
            }
            book.save(&[LedgerKey::Journal, LedgerKey::Watches, LedgerKey::Digest])
        };
        saving.await
    }

    /// The nightly look over memory and threads.
    pub(crate) fn reconcile(self: &Arc<Self>, due: i64) -> BoxFuture<'static, Result<()>> {
        match nightly() {
            Ok(watch) => self.start_watch(watch, due, None),
            Err(error) => Box::pin(std::future::ready(Err(error))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(fields: Value) -> WatchRecord {
        let mut row = json!({
            "id": "w", "title": "W", "instruction": "Look", "news": "Any",
            "createdAt": "2026-01-01T00:00:00.000Z",
        });
        row.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        serde_json::from_value(row).unwrap()
    }

    #[test]
    fn a_watch_that_finds_nothing_looks_less_often() {
        let created = time::parse_iso("2026-01-01T00:00:00.000Z").unwrap();
        for (empty, minutes) in [(0, 10), (1, 10), (2, 20), (3, 40), (9, 40)] {
            let every = json!({ "when": { "every": { "minutes": 10 } }, "emptyRuns": empty });
            let due = due_at(&watch(every), created, |_| None);
            assert_eq!(due, Some(created + minutes * MINUTE));
        }
    }

    #[test]
    fn a_daily_watch_runs_once_after_its_time_and_follows_the_end_of_the_rest() {
        let noon = local_timestamp("2026-01-07T12:00").unwrap();
        let all = json!([0, 1, 2, 3, 4, 5, 6]);
        let daily = json!({ "when": { "daily": { "time": "rest_end", "days": all } } });
        let at = |clock: &str| local_timestamp(&format!("2026-01-07T{clock}"));
        assert_eq!(due_at(&watch(daily.clone()), noon, |_| None), at("09:00"));
        let late = |_| Some("10:30".to_owned());
        assert_eq!(due_at(&watch(daily.clone()), noon, late), at("10:30"));
        let mut ran = watch(daily);
        ran.watch.last_run_at = Some(time::iso(noon - MINUTE));
        assert_eq!(due_at(&ran, noon, |_| None), None);
        // Noon is a Wednesday: a watch for Mondays slept through its day runs for that day.
        let other = json!({ "when": { "daily": { "time": "08:00", "days": [1] } } });
        let monday = local_timestamp("2026-01-05T08:00");
        assert_eq!(due_at(&watch(other), noon, |_| None), monday);
    }

    #[test]
    fn a_run_that_waited_for_the_rest_to_end_is_due() {
        let pending = "2026-01-02T03:04:05.000Z";
        let row = json!({ "when": { "event": "incident" }, "pendingAt": pending });
        assert_eq!(due_at(&watch(row), 0, |_| None), time::parse_iso(pending));
    }
}
