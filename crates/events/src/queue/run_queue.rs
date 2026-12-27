use fl_base::hash::new_id;
use fl_base::time::now_ms;
use fl_base::{Error, Result};
use fl_proto::{Issue, Validate};
use serde_json::Value;

use super::item::{NewQueueItem, QueueItem, QueueItemMode, QueueItemState, SerializedQueue};

/// The messages of one chat in the order they will run.
#[derive(Debug, Default)]
pub struct RunQueue {
    items: Vec<QueueItem>,
    /// The message the user is rewriting. It is not kept over a restart.
    held: Option<String>,
    /// The mode that was asked for while the held message was next.
    refused: Option<Option<QueueItemMode>>,
}

fn state_error(id: &str, state: QueueItemState, action: &str) -> Error {
    Error::invalid(format!(
        "cannot {action} queue item {id} in state {}",
        state.as_str()
    ))
}

fn rejected(issue: Issue) -> Error {
    Error::invalid(issue.to_string())
}

fn now() -> u64 {
    u64::try_from(now_ms()).unwrap_or(0)
}

/// Neither delivered nor on its way.
fn open(item: &QueueItem, action: &str) -> Result<()> {
    if item.state != QueueItemState::Pending {
        return Err(state_error(&item.id, item.state, action));
    }
    if item.dispatched_at.is_some() {
        return Err(state_error(&item.id, QueueItemState::Sending, action));
    }
    Ok(())
}

impl RunQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads what `serialize` gave.
    pub fn restore(serialized: Value) -> Result<Self> {
        let mut data: SerializedQueue = fl_base::json::read(serialized)?;
        data.validate("").map_err(rejected)?;
        Ok(Self {
            items: data.items,
            ..Self::default()
        })
    }

    /// Adds an item; with a client id the same message sent twice stays one item.
    pub fn add(&mut self, new: NewQueueItem) -> Result<QueueItem> {
        let known = new
            .id
            .as_ref()
            .and_then(|id| self.items.iter().find(|item| item.id == *id));
        if let Some(existing) = known {
            return Ok(existing.clone());
        }
        let mut item = QueueItem {
            id: new.id.unwrap_or_else(|| new_id("q")),
            text: new.text,
            mode: new.mode.unwrap_or(QueueItemMode::Queue),
            actor: new.actor,
            orchestrator: new
                .orchestrator
                .filter(|orchestrator| !orchestrator.is_empty()),
            created_at: now(),
            dispatched_at: None,
            attachments: new.attachments.filter(|paths| !paths.is_empty()),
            attachment_snapshot: new.attachment_snapshot,
            contexts: new.contexts,
            voice_share: new.voice_share,
            surface: new.surface,
            state: QueueItemState::Pending,
        };
        item.validate("").map_err(rejected)?;
        self.items.push(item.clone());
        Ok(item)
    }

    pub fn edit(&mut self, id: &str, text: &str) -> Result<QueueItem> {
        let index = self.index(id)?;
        let item = &mut self.items[index];
        open(item, "edit")?;
        let mut next = QueueItem {
            text: text.to_owned(),
            ..item.clone()
        };
        next.validate("").map_err(rejected)?;
        item.clone_from(&next);
        self.release(id);
        Ok(next)
    }

    pub fn remove(&mut self, id: &str) -> Result<QueueItem> {
        let index = self.index(id)?;
        open(&self.items[index], "remove")?;
        self.release(id);
        Ok(self.items.remove(index))
    }

    /// Keeps a waiting message, and those behind it, from going out while it is rewritten.
    // ponytail: one held message a chat, and a window that dies while editing leaves it held until
    // the message is edited, sent or removed, or the core restarts; tie it to the client if so.
    pub fn hold(&mut self, id: &str) -> Result<()> {
        let index = self.index(id)?;
        open(&self.items[index], "hold")?;
        self.held = Some(id.to_owned());
        self.refused = None;
        Ok(())
    }

    pub fn release(&mut self, id: &str) {
        if self.held.as_deref() == Some(id) {
            self.held = None;
            self.refused = None;
        }
    }

    /// What was asked for while the held message `id` stood in the way.
    pub fn refused_by(&self, id: &str) -> Option<Option<QueueItemMode>> {
        self.refused.filter(|_| self.held.as_deref() == Some(id))
    }

    /// Promotes a pending item to immediate steering and moves it ahead of unpromoted items.
    pub fn promote(&mut self, id: &str, dispatched_at: Option<u64>) -> Result<QueueItem> {
        let index = self.index(id)?;
        self.release(id);
        let item = &mut self.items[index];
        if item.state != QueueItemState::Pending {
            return Err(state_error(id, item.state, "send"));
        }
        item.mode = QueueItemMode::Steer;
        if item.dispatched_at.is_none() {
            item.dispatched_at = Some(dispatched_at.unwrap_or_else(now));
            let waits = |item: &QueueItem| {
                item.state == QueueItemState::Pending && item.dispatched_at.is_none()
            };
            let target = self.items[..index].iter().position(waits).unwrap_or(index);
            self.items[target..=index].rotate_right(1);
            return Ok(self.items[target].clone());
        }
        Ok(item.clone())
    }

    /// Reverts visual dispatch markers on undelivered items after an interrupted or stopped run.
    /// Tells whether there were any.
    pub fn clear_dispatched(&mut self) -> bool {
        let mut changed = false;
        for item in &mut self.items {
            if item.state == QueueItemState::Pending {
                changed |= item.dispatched_at.take().is_some();
            }
        }
        changed
    }

    pub fn list(&self) -> &[QueueItem] {
        &self.items
    }

    /// Hands out the first pending item of `mode`, or of any mode, and marks it as being sent.
    pub fn take_next(&mut self, mode: Option<QueueItemMode>) -> Option<QueueItem> {
        let next = self.items.iter_mut().find(|item| {
            item.state == QueueItemState::Pending && mode.is_none_or(|mode| item.mode == mode)
        })?;
        if self.held.as_ref() == Some(&next.id) {
            self.refused = Some(mode);
            return None;
        }
        next.state = QueueItemState::Sending;
        Some(next.clone())
    }

    /// Hands out a pending item and marks it as being sent.
    pub fn take_by_id(&mut self, id: &str) -> Result<QueueItem> {
        self.pass(
            id,
            &[QueueItemState::Pending],
            QueueItemState::Sending,
            "send",
        )
    }

    pub fn mark_sent(&mut self, id: &str) -> Result<QueueItem> {
        self.pass(
            id,
            &[QueueItemState::Sending],
            QueueItemState::Sent,
            "mark sent",
        )
    }

    pub fn mark_cancelled(&mut self, id: &str) -> Result<QueueItem> {
        let from = [QueueItemState::Pending, QueueItemState::Sending];
        self.pass(id, &from, QueueItemState::Cancelled, "cancel")
    }

    /// Items that still matter after a restart: sent and cancelled ones are dropped.
    pub fn serialize(&self) -> SerializedQueue {
        let open = |item: &&QueueItem| {
            matches!(
                item.state,
                QueueItemState::Pending | QueueItemState::Sending
            )
        };
        SerializedQueue {
            version: 1,
            items: self.items.iter().filter(open).cloned().collect(),
        }
    }

    fn pass(
        &mut self,
        id: &str,
        from: &[QueueItemState],
        to: QueueItemState,
        action: &str,
    ) -> Result<QueueItem> {
        let index = self.index(id)?;
        let item = &mut self.items[index];
        if !from.contains(&item.state) {
            return Err(state_error(id, item.state, action));
        }
        item.state = to;
        Ok(item.clone())
    }

    fn index(&self, id: &str) -> Result<usize> {
        self.items
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| Error::invalid(format!("queue item not found: {id}")))
    }
}
