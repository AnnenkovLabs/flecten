//! Messages the person wants to hear again later.

use std::sync::{Arc, Mutex};

use fl_atlas::lines::{Ledger, MINUTE, Saving, render};
use fl_base::{BoxFuture, Error, Result, prompt, time};
use fl_proto_services::lines::{LinesDevice, LinesJournalKind, LinesSnoozeUntil};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::line::Line;
use crate::lock;

const FILE: &str = "snoozes.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snooze {
    pub tool_call_id: String,
    pub until: LinesSnoozeUntil,
    text: String,
    sent: String,
    /// Its moment has come, but the line was paused.
    #[serde(default)]
    ready: bool,
}

/// The snoozed messages of one line.
#[derive(Default)]
pub(crate) struct Snoozes(Mutex<Vec<Snooze>>);

/// What just happened, for the snoozes that wait for it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Moment {
    /// The person is at the desktop.
    pub desk: bool,
    /// They are back after a rest.
    pub back: bool,
}

impl Snoozes {
    pub fn read(book: &Ledger) -> Result<Self> {
        let rows = match book.files.read(FILE)? {
            Some(rows) => fl_base::json::from_value(rows)
                .map_err(|error| Error::invalid(format!("{FILE}: {error}")))?,
            None => Vec::new(),
        };
        Ok(Self(Mutex::new(rows)))
    }

    pub fn items(&self) -> Vec<Snooze> {
        lock(&self.0).clone()
    }
}

impl Line {
    fn save_snoozes(&self) -> Saving {
        self.home.changed();
        let rows = json!(*lock(&self.snoozes.0));
        lock(&self.book).files.save(FILE, &rows)
    }

    /// Brings the message of a `say` call back later.
    pub fn snooze(
        self: Arc<Self>,
        tool_call_id: String,
        until: LinesSnoozeUntil,
    ) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            let said = {
                let book = lock(&self.book);
                book.journal.iter().rev().find_map(|entry| {
                    let say = entry.says.iter().find(|say| say.id == tool_call_id)?;
                    let sent = say.at.clone().unwrap_or_else(|| entry.at.clone());
                    Some((say.args.text.clone(), sent))
                })
            };
            let (text, sent) = said.ok_or_else(|| Error::invalid("Unknown message"))?;
            let presence = self.home.presence().value.clone();
            let now = time::now_ms();
            let here = presence.device == Some(LinesDevice::Desktop)
                && presence
                    .last_active_at
                    .as_deref()
                    .and_then(time::parse_iso)
                    .is_some_and(|at| now - at < 10 * MINUTE);
            {
                let mut items = lock(&self.snoozes.0);
                items.retain(|item| item.tool_call_id != tool_call_id);
                items.push(Snooze {
                    ready: here && matches!(until, LinesSnoozeUntil::Desk { .. }),
                    tool_call_id,
                    until,
                    text,
                    sent,
                });
            }
            self.save_snoozes().await?;
            self.fire_snoozes(now, Moment::default()).await
        })
    }

    /// Wakes the line with every snoozed message whose moment has come.
    pub(crate) async fn fire_snoozes(self: &Arc<Self>, now: i64, moment: Moment) -> Result<()> {
        let is_due = |item: &Snooze| {
            item.ready
                || match &item.until {
                    LinesSnoozeUntil::At { at } => time::parse_iso(at).is_some_and(|at| at <= now),
                    LinesSnoozeUntil::Desk { .. } => moment.desk,
                    LinesSnoozeUntil::Back { .. } => moment.back,
                }
        };
        let paused = self.paused();
        let due: Vec<_> = {
            let mut items = lock(&self.snoozes.0);
            if !items.iter().any(is_due) {
                return Ok(());
            }
            if paused {
                items
                    .iter_mut()
                    .filter(|item| is_due(item))
                    .for_each(|item| item.ready = true);
                Vec::new()
            } else {
                let (due, left) = std::mem::take(&mut *items).into_iter().partition(is_due);
                *items = left;
                due
            }
        };
        // Each turn writes its row before the snoozes lose the item, so no crash drops a reminder.
        for item in due {
            let sent = time::parse_iso(&item.sent).unwrap_or(now);
            let prompt = render(
                &prompt!("lines/snoozed.md"),
                &[
                    ("time", &time::local_date_time(now)),
                    ("sent", &time::local_date_time(sent)),
                    ("text", &item.text),
                ],
            );
            let turn = self.internal(LinesJournalKind::Snooze, "reminder", prompt, None);
            self.background(Box::pin(async move { turn.await.map(|_| ()) }));
        }
        self.save_snoozes().await
    }
}
