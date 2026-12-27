//! How the words of a line reach the person.

use std::sync::Arc;

use fl_atlas::lines::{DigestRecord, Journal, Ledger, LedgerKey, Say, plain_text};
use fl_base::{Error, Result, time, utf16};
use fl_events::tool::ToolCall;
use fl_events::{Event, EventKind, ToolResult};
use fl_proto_services::lines::{
    LinesDecision, LinesDevice, LinesDigestItem, LinesHeld, LinesJournalKind, LinesPresenceState,
    LinesReactArgs, LinesSayArgs, LinesSayResult, LinesWaitingOn,
};
use serde_json::{Value, json};

use crate::line::Line;
use crate::lock;
use crate::options::Here;

/// Sent once nothing is locked any more.
enum Out {
    Push(String),
    Channel {
        key: String,
        plain: String,
        markdown: String,
    },
}

/// Why a message waits. The person's own turns and what they asked to hear always pass.
fn held(book: &Ledger, entry: &Journal, here: Here, paused: bool) -> Option<LinesHeld> {
    if !entry.background {
        return None;
    }
    if paused {
        return Some(LinesHeld::Paused);
    }
    // A background row of kind `Message` is the answer to a question: the person waits for it.
    if matches!(
        entry.kind,
        LinesJournalKind::Snooze | LinesJournalKind::Message
    ) {
        return None;
    }
    let requested = entry
        .thread_id
        .as_ref()
        .is_some_and(|id| book.channels.requested.contains(id));
    if requested {
        return None;
    }
    let expected = matches!(
        entry.kind,
        LinesJournalKind::FirstRun | LinesJournalKind::Digest
    );
    if !book.line.initiative && !expected {
        return Some(LinesHeld::InitiativeOff);
    }
    if here.quiet {
        return Some(LinesHeld::QuietHours);
    }
    (here.state == LinesPresenceState::Away).then_some(LinesHeld::Away)
}

/// The end of a turn as the `done` tool writes it.
fn done_data() -> Value {
    json!({ "kind": "done", "summary": "", "evidence": [] })
}

/// The result of a `say` call. `extra` is added to its data.
pub(crate) fn receipt(result: &LinesSayResult, extra: Option<Value>, done: bool) -> ToolResult {
    let output = match result.held {
        _ if result.delivered => "Delivered.".to_owned(),
        Some(held) => format!("Held: {}", held.as_str()),
        None => "Held: undefined".to_owned(),
    };
    let mut data = json!(result);
    for more in [extra, done.then(done_data)].into_iter().flatten() {
        if let (Value::Object(data), Value::Object(more)) = (&mut data, more) {
            data.extend(more);
        }
    }
    ToolResult {
        data: Some(data),
        terminate: Some(done),
        ..ToolResult::ok(output)
    }
}

/// Counts a message and decides which ways it goes beside the chat.
fn deliver(book: &mut Ledger, entry: &Journal, say: &Say, here: Here) -> Vec<Out> {
    let proactive = entry.background;
    // Unread until a window shows it or the person writes.
    book.channels.unread += 1;
    if here.resting() && proactive {
        book.channels.away_messages += 1;
        return Vec::new();
    }
    if here.device == Some(LinesDevice::Desktop) && here.state == LinesPresenceState::Active {
        return Vec::new();
    }
    let plain = plain_text(&say.args.text);
    let mut out = Vec::new();
    if proactive {
        out.push(Out::Push(utf16::head(&plain, 200).to_owned()));
    }
    let own = entry
        .origin
        .as_ref()
        .and_then(|origin| origin.channel.clone());
    let key = own.or_else(|| {
        // They write through a plugin now, so the answer goes there too.
        let through = here.last_writer == Some(LinesDevice::Plugin);
        let mut origins = book.journal.iter().rev().filter_map(|e| e.origin.as_ref());
        origins
            .find(|origin| through && origin.device == LinesDevice::Plugin)?
            .channel
            .clone()
    });
    if let Some(key) = key {
        out.push(Out::Channel {
            key,
            plain,
            markdown: say.args.text.clone(),
        });
    }
    out
}

impl Line {
    fn send_out(&self, out: Vec<Out>) {
        if out.is_empty() {
            return;
        }
        let name = lock(&self.book).line.name.clone();
        for item in out {
            match item {
                Out::Push(text) => (self.home.options.push)(&self.id, &name, &text, false),
                Out::Channel {
                    key,
                    plain,
                    markdown,
                } => self.home.plugins.send(&key, plain, markdown),
            }
        }
    }

    /// Delivers the message of a `say` call, or holds it for the digest.
    pub(crate) async fn speak(&self, id: String, args: LinesSayArgs) -> Result<ToolResult> {
        let (here, paused) = (self.home.here(), self.paused());
        let (out, result, done, saving) = {
            let mut book = lock(&self.book);
            let entry = book.current().cloned();
            let entry = entry.ok_or_else(|| Error::invalid("No active turn."))?;
            let now = time::now_iso();
            for thread in &mut book.threads {
                if !args.threads.contains(&thread.id) {
                    continue;
                }
                thread.wake_at = None;
                if thread.waiting_on == Some(LinesWaitingOn::Lines) {
                    thread.waiting_on = None;
                }
                thread.updated_at = now.clone();
            }
            let held = held(&book, &entry, here, paused);
            let result = LinesSayResult {
                delivered: held.is_none(),
                proactive: entry.background,
                held,
                feedback: None,
            };
            let done = args.done;
            let say = Say {
                id: id.clone(),
                args,
                at: Some(now.clone()),
                result: result.clone(),
                feedback: None,
                feedback_line: None,
            };
            let out = match held {
                Some(held) => {
                    let item = LinesDigestItem {
                        at: now,
                        source: entry.entry.source.clone(),
                        text: say.args.text.clone(),
                        act: None,
                    };
                    book.digest.push(DigestRecord {
                        item,
                        call_id: (held == LinesHeld::Away).then(|| id.clone()),
                    });
                    Vec::new()
                }
                None => deliver(&mut book, &entry, &say, here),
            };
            if let Some(row) = book.entry_mut(&entry.entry.id) {
                row.says.push(say);
                match held {
                    Some(held) => row.entry.reason = held.as_str().to_owned(),
                    None => drop(row.entry.tool_call_id.get_or_insert(id)),
                }
            }
            let saving = book.save(&[
                LedgerKey::Digest,
                LedgerKey::Journal,
                LedgerKey::Threads,
                LedgerKey::Channels,
            ]);
            (out, result, done, saving)
        };
        self.send_out(out);
        saving.await?;
        Ok(receipt(&result, None, done))
    }

    /// Puts an emoji on a message of the person: no notification, no unread, no quiet hours.
    pub(crate) async fn react(&self, args: LinesReactArgs) -> Result<ToolResult> {
        let (origin, saving) = {
            let mut book = lock(&self.book);
            if book.current().is_none_or(|entry| entry.background) {
                return Err(Error::invalid(
                    "react works only in a turn the person started. Use say.",
                ));
            }
            let wanted = args.message.as_deref().filter(|id| !id.is_empty());
            let target = book.journal.iter_mut().rev().find(|entry| {
                entry.origin.is_some() && wanted.is_none_or(|id| entry.entry.id == id)
            });
            let target = target.ok_or_else(|| Error::invalid("Unknown message id."))?;
            target.reaction = Some(args.emoji.clone()).filter(|emoji| !emoji.is_empty());
            let origin = target.origin.clone();
            (origin, book.save(&[LedgerKey::Journal]))
        };
        if let Some((channel, message)) =
            origin.and_then(|origin| Some((origin.channel?, origin.react_to?)))
        {
            self.home
                .plugins
                .react(&channel, message, args.emoji.clone());
        }
        saving.await?;
        let output = match args.emoji.is_empty() {
            true => "Reaction removed.",
            false => "Reacted.",
        };
        Ok(ToolResult {
            data: args.done.then(done_data),
            terminate: Some(args.done),
            ..ToolResult::ok(output.to_owned())
        })
    }

    /// Delivers what was held while the person was away, now that they are back.
    pub(crate) async fn deliver_on_return(self: &Arc<Self>) -> Result<()> {
        let here = self.home.here();
        if here.quiet || self.paused() {
            return Ok(());
        }
        let (out, events, saving) = {
            let mut book = lock(&self.book);
            let mut out = Vec::new();
            let mut events = Vec::new();
            let missed = std::mem::take(&mut book.channels.away_messages);
            if missed > 0 {
                let name = &book.line.name;
                out.push(Out::Push(format!(
                    "{name}: {missed} messages while you were away."
                )));
            }
            let waiting: Vec<_> = book
                .digest
                .iter()
                .filter_map(|item| item.call_id.clone())
                .collect();
            for id in waiting {
                let mut found = None;
                for entry in &mut book.journal {
                    let Some(say) = entry.says.iter_mut().find(|say| say.id == id) else {
                        continue;
                    };
                    say.result = LinesSayResult {
                        delivered: true,
                        proactive: true,
                        held: None,
                        feedback: None,
                    };
                    let say = say.clone();
                    entry.entry.decision = LinesDecision::Spoke;
                    entry.entry.tool_call_id.get_or_insert_with(|| id.clone());
                    found = Some((entry.clone(), say));
                    break;
                }
                let Some((entry, say)) = found else { continue };
                out.extend(deliver(&mut book, &entry, &say, here));
                let call = ToolCall {
                    id: say.id.clone(),
                    name: "say".to_owned(),
                    args: json!(say.args),
                    extra_content: None,
                };
                let result = Box::new(receipt(&say.result, None, say.args.done));
                events.push(EventKind::ToolFinished { call, result });
                book.digest
                    .retain(|item| item.call_id.as_ref() != Some(&id));
            }
            let saving = book.save(&[LedgerKey::Channels, LedgerKey::Digest, LedgerKey::Journal]);
            (out, events, saving)
        };
        self.send_out(out);
        for event in events {
            let pool = &self.home.options.pool;
            pool.publish(Event::new(&self.session_id, event));
        }
        saving.await
    }
}
