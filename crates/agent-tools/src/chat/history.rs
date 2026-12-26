//! What one walk over a journal says: the words of a chat, its model, tokens and context.

use fl_base::redact::redact;
use fl_base::utf16;
use fl_events::event::{RunRole, UsageSource};
use fl_events::{Event, EventKind, Usage, is_user_message};
use indexmap::IndexMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Who {
    User,
    Reply,
}

pub(super) struct Line {
    pub(super) who: Who,
    /// Number of the user message this line is, or answers.
    pub(super) message: u64,
    pub(super) text: String,
}

pub(super) fn conversation(events: &[Event]) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut message = 0;
    for event in events {
        if is_user_message(event) {
            message += 1;
            let text = match &event.kind {
                EventKind::SessionStarted(started) => started.prompt.clone(),
                EventKind::SteerApplied(steer) => steer.text.clone(),
                _ => String::new(),
            };
            lines.push(Line {
                who: Who::User,
                message,
                text,
            });
        } else if let EventKind::MessageFinished(finished) = &event.kind {
            let text = finished
                .display
                .as_ref()
                .map_or(&finished.text, |display| &display.text);
            if !fl_base::strings::trim(text).is_empty() {
                lines.push(Line {
                    who: Who::Reply,
                    message,
                    text: text.clone(),
                });
            }
        }
    }
    lines
}

const BEFORE: usize = 80;
const AFTER: usize = 160;

pub(super) struct Hit<'a> {
    pub(super) line: &'a Line,
    pub(super) excerpt: String,
}

/// Lines that hold the query, newest first, each cut around the hit.
pub(super) fn hits<'a>(lines: &'a [Line], query: &str) -> Vec<Hit<'a>> {
    let needle = query.to_lowercase();
    lines
        .iter()
        .rev()
        .filter_map(|line| {
            // Redacted first, so the cut lines up and no secret survives as a fragment.
            let safe = redact(&line.text);
            let lower = safe.to_lowercase();
            let at = utf16::len(&lower[..lower.find(&needle)?]);
            let start = at.saturating_sub(BEFORE);
            let end = at + utf16::len(&needle) + AFTER;
            let length = utf16::len(&safe);
            let excerpt = utf16::slice(&safe, start, end.min(length)).replace('\n', " ");
            let head = if start > 0 { "…" } else { "" };
            let tail = if end < length { "…" } else { "" };
            Some(Hit {
                line,
                excerpt: format!("{head}{}{tail}", fl_base::strings::trim(&excerpt)),
            })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub(super) struct Choice {
    pub(super) provider: String,
    pub(super) model: String,
}

pub(super) struct Context {
    pub(super) used: u64,
    pub(super) window: u64,
    pub(super) reserve: u64,
    pub(super) reported: bool,
}

#[derive(Default)]
pub(super) struct Spent {
    pub(super) choice: Option<Choice>,
    /// Tokens by `provider/model`.
    pub(super) models: IndexMap<String, (Choice, Usage)>,
    pub(super) unreported: u64,
    pub(super) context: Option<Context>,
    pub(super) compactions: u64,
    worker: Option<Choice>,
}

impl Spent {
    fn walk(&mut self, event: &Event, in_worker: bool) {
        match &event.kind {
            EventKind::WorkerEvent { event } => self.walk(event, true),
            EventKind::ModelSelected(selected) => {
                let choice = Choice {
                    provider: selected.provider.clone(),
                    model: selected.model.clone(),
                };
                if in_worker {
                    self.worker = Some(choice);
                } else {
                    self.choice = Some(choice);
                }
            }
            EventKind::SessionStarted(started) => {
                let choice = Choice {
                    provider: started.provider.clone(),
                    model: started.model.clone(),
                };
                if in_worker {
                    self.worker = Some(choice);
                } else if started.role != Some(RunRole::Worker) {
                    self.choice = Some(choice);
                }
            }
            EventKind::Usage {
                usage,
                provider,
                model,
                ..
            } => {
                let current = if in_worker {
                    &self.worker
                } else {
                    &self.choice
                };
                let named = |given: &Option<String>, pick: fn(&Choice) -> &String| {
                    given
                        .clone()
                        .or_else(|| current.as_ref().map(|choice| pick(choice).clone()))
                        .unwrap_or_else(|| "unknown".to_owned())
                };
                let choice = Choice {
                    provider: named(provider, |choice| &choice.provider),
                    model: named(model, |choice| &choice.model),
                };
                let key = format!("{}/{}", choice.provider, choice.model);
                let (_, total) = self
                    .models
                    .entry(key)
                    .or_insert_with(|| (choice, Usage::default()));
                total.input += usage.input;
                total.output += usage.output;
                total.cached += usage.cached;
                let written = total.cache_write.unwrap_or(0) + usage.cache_write.unwrap_or(0);
                total.cache_write = Some(written);
            }
            EventKind::UsageUnavailable { .. } => self.unreported += 1,
            EventKind::ContextUsage {
                used,
                window,
                reserve,
                source,
            } if !in_worker => {
                self.context = Some(Context {
                    used: *used,
                    window: *window,
                    reserve: *reserve,
                    reported: *source == UsageSource::Provider,
                });
            }
            EventKind::ContextCompacted(_) if !in_worker => self.compactions += 1,
            _ => {}
        }
    }
}

pub(super) fn spent(events: &[Event]) -> Spent {
    let mut spent = Spent::default();
    for event in events {
        spent.walk(event, false);
    }
    spent
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(value: serde_json::Value) -> Event {
        Event::parse(value).expect("a valid event")
    }

    #[test]
    fn hits_are_cut_from_the_newest_line_first() {
        let long = format!("{}Needle{}", "a".repeat(200), "b".repeat(200));
        let lines = [
            Line {
                who: Who::User,
                message: 1,
                text: "no".into(),
            },
            Line {
                who: Who::Reply,
                message: 1,
                text: long,
            },
        ];
        let found = hits(&lines, "needle");
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].excerpt,
            format!("…{}Needle{}…", "a".repeat(80), "b".repeat(160))
        );
    }

    #[test]
    fn worker_usage_counts_for_its_own_model() {
        let start = |model: &str, role: &str| json!({"type": "session.started", "sessionId": "s", "provider": "p", "model": model, "role": role, "prompt": "go"});
        let usage = json!({"type": "usage", "sessionId": "s", "usage": {"input": 5, "output": 1, "cached": 0}});
        let worker = |inner: serde_json::Value| json!({"type": "worker.event", "sessionId": "s", "event": inner});
        let events = [
            event(start("main", "talker")),
            event(worker(start("small", "worker"))),
            event(worker(usage.clone())),
            event(usage),
        ];
        let spent = spent(&events);
        assert_eq!(
            spent.models.keys().collect::<Vec<_>>(),
            ["p/small", "p/main"]
        );
        assert_eq!(
            spent.choice.map(|choice| choice.model).as_deref(),
            Some("main")
        );
    }
}
