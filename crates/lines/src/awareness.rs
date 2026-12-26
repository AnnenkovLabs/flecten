//! What the person does in Flecten, as a line hears of it.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use fl_atlas::lines::{MINUTE, render};
use fl_base::{Result, prompt, redact, strings, time};
use fl_proto_services::lines::{LinesDevice, LinesJournalKind, LinesTrust};
use fl_proto_services::lines_activity::{LinesAction, LinesActionBatch, LinesActionKind};

use crate::lock;
use crate::runtime::LinesRuntime;
use crate::wake::Wake;

const KEPT: usize = 200;
const SHOWN: usize = 15;
const ERROR_KEY: &str = "error:";

fn one_line(text: &str) -> String {
    let text = redact::redact(text);
    text.split(strings::is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The last actions per device, in memory only.
#[derive(Default)]
pub(crate) struct Awareness(HashMap<&'static str, VecDeque<LinesAction>>);

impl Awareness {
    pub fn add(&mut self, batch: &LinesActionBatch) {
        let skew = time::now_ms() as f64 - batch.now;
        let kept = self.0.entry(batch.device.as_str()).or_default();
        kept.extend(batch.actions.iter().map(|action| LinesAction {
            at: action.at + skew,
            ..action.clone()
        }));
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }

    /// The block for a message or a wake: the last things after `since`, or nothing.
    pub fn block(&self, device: LinesDevice, since: i64, now: i64) -> Option<String> {
        let kept = self.0.get(device.as_str())?;
        let recent: Vec<_> = kept
            .iter()
            .filter(|action| action.at > since as f64)
            .collect();
        let recent = &recent[recent.len().saturating_sub(SHOWN)..];
        if recent.is_empty() {
            return None;
        }
        let events: Vec<_> = recent.iter().map(|action| describe(action, now)).collect();
        Some(render(
            &prompt!("lines/recent-actions.md"),
            &[("events", &events.join("\n"))],
        ))
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

fn age(ms: f64) -> String {
    let seconds = (ms / 1000.0).round().max(0.0);
    if seconds < 90.0 {
        return format!("{seconds} s ago");
    }
    let minutes = (seconds / 60.0).round();
    match minutes < 90.0 {
        true => format!("{minutes} min ago"),
        false => format!("{} h ago", (minutes / 60.0).round()),
    }
}

fn describe(action: &LinesAction, now: i64) -> String {
    let name = one_line(&action.name);
    let what = match action.kind {
        LinesActionKind::Press => {
            let disabled = match action.disabled {
                Some(true) => "the disabled ",
                _ => "",
            };
            let state = action.state.as_deref().filter(|state| !state.is_empty());
            let after = state.map_or(String::new(), |state| format!(", now {}", one_line(state)));
            let role = action.role.as_deref().unwrap_or("control");
            format!("pressed {disabled}{role} \"{name}\"{after}")
        }
        LinesActionKind::Open => format!("opened {name}"),
        LinesActionKind::Error => format!("saw an error: \"{name}\""),
        LinesActionKind::Run => format!("a run {name}"),
    };
    let place: Vec<_> = [Some(action.screen.as_str()), action.region.as_deref()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .map(one_line)
        .collect();
    let age = age(now as f64 - action.at);
    format!("- {age}, {}: {what}", place.join(" > "))
}

/// An error the person was shown may be worth a word, through the gate and the usual rules.
pub(crate) async fn wake_on_error(
    home: Arc<LinesRuntime>,
    device: LinesDevice,
    error: LinesAction,
) -> Result<()> {
    let lines = home.lines();
    let text = one_line(&error.name);
    let tail = format!("\n{text}");
    let now = time::now_ms();
    for line in &lines {
        let book = lock(&line.book);
        // The chat of a line and its tasks report their failures themselves.
        let own = error.session_id.as_ref().is_some_and(|id| {
            book.session_id == *id || book.tasks.iter().any(|task| task.session_id == *id)
        });
        let told = book.journal.iter().any(|entry| {
            let key = entry.dedupe_key.as_deref().unwrap_or_default();
            key.starts_with(ERROR_KEY)
                && key.ends_with(&tail)
                && time::parse_iso(&entry.at).is_some_and(|at| now - at < 60 * MINUTE)
        });
        if own || told {
            return Ok(());
        }
    }
    let project = error.project.filter(|project| !project.is_empty());
    let named = project.as_ref().and_then(|project| {
        lines.iter().find(|line| {
            let projects = &lock(&line.book).line.projects;
            projects.as_ref().is_some_and(|all| all.contains(project))
        })
    });
    let line = match named {
        Some(line) => line.clone(),
        None => home.first()?,
    };
    let recent = home.awareness().block(device, now - 10 * MINUTE, now);
    let mut body = format!("Error shown to the person: {text}");
    if let Some(recent) = recent {
        body = format!("{body}\n\n{recent}");
    }
    let wake = Wake {
        reason: Some("error shown".to_owned()),
        project,
        ..Wake::new(
            LinesJournalKind::Incident,
            "Flecten",
            LinesTrust::Relay,
            format!("{ERROR_KEY}{now}{tail}"),
            body,
        )
    };
    line.event(wake).await
}
