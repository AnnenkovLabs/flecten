//! What Twin is told when it wakes: what changed and where to look, never the work itself.

use std::cmp::Reverse;
use std::path::Path;

use fl_base::markdown::markdown_data;
use fl_base::{Result, utf16};
use fl_proto_services::twin::{TwinArea, TwinDelegateInput, TwinEntry, TwinLayer};
use fl_twin_data::{area_index, words_of_entry_at};

const MAX_MESSAGES: usize = 10_000;
const MAX_RULES: usize = 8_000;

/// The places Twin can look at.
pub(crate) struct WakePlaces<'a> {
    /// The journal of the chat.
    pub trajectory: Option<&'a Path>,
    pub library: &'a Path,
    pub desk: &'a Path,
    pub browser: bool,
}

/// The last messages that fit, the first of them cut at its start.
fn recent(messages: &[String]) -> Vec<&str> {
    let mut room = MAX_MESSAGES;
    let mut kept = Vec::new();
    for message in messages.iter().rev() {
        if room == 0 {
            break;
        }
        let part = utf16::tail(message, room);
        kept.push(part);
        room -= utf16::len(part);
    }
    kept.reverse();
    kept
}

/// Rules about everything, the newest first. They are the only text of the library that always
/// goes along.
fn everywhere(entries: &[TwinEntry]) -> String {
    let mut room = MAX_RULES;
    let mut rows = Vec::new();
    let mut left_out = 0;
    let is_general = |entry: &&TwinEntry| {
        entry.candidate.area.is_none() && entry.candidate.layer == TwinLayer::Rule
    };
    let mut rules: Vec<&TwinEntry> = entries.iter().filter(is_general).collect();
    rules.sort_by_cached_key(|entry| Reverse(words_of_entry_at(entry)));
    for entry in rules.into_iter().map(|entry| &entry.candidate) {
        let mut row = format!(
            "- `{}` {} ({})",
            entry.id, entry.content, entry.applies_when
        );
        if !entry.voice.is_empty() {
            row.push_str(&format!(" In my words: {}", entry.voice));
        }
        let size = utf16::len(&row);
        if size <= room {
            rows.push(row);
            room -= size;
        } else {
            left_out += 1;
        }
    }
    if left_out > 0 {
        rows.push(format!(
            "- {left_out} older rule(s) did not fit here: read them in the library."
        ));
    }
    rows.join("\n")
}

fn area_name(area: &TwinArea) -> String {
    match &area.subtype {
        Some(subtype) => format!("{} / {subtype}", area.area_type),
        None => area.area_type.clone(),
    }
}

/// The message of one look.
pub(crate) fn wake_message(
    input: &TwinDelegateInput,
    entries: &[TwinEntry],
    places: &WakePlaces<'_>,
) -> Result<String> {
    let mut lines = vec![format!("# Moment: {}", input.phase.as_str()), String::new()];
    if !input.directive.is_empty() {
        lines.extend([input.directive.clone(), String::new()]);
    }
    let trajectory = places.trajectory.map(|path| path.display().to_string());
    let trajectory = trajectory.unwrap_or_else(|| "not available for this chat".to_owned());
    lines.push(format!("- Trajectory: {trajectory}"));
    if let Some(since) = input.since.as_ref().filter(|since| !since.is_empty()) {
        lines.push(format!("- New since you last looked: steps after {since}"));
    }
    lines.push(format!("- Library: {}", places.library.display()));
    lines.push(format!("- Desk: {}", places.desk.display()));
    let browser = if places.browser {
        "available"
    } else {
        "not available"
    };
    lines.push(format!("- Browser: {browser}"));
    if let Some(areas) = input.areas.as_ref().filter(|areas| !areas.is_empty()) {
        let names: Vec<String> = areas.iter().map(area_name).collect();
        lines.push(format!("- Areas so far: {}", names.join(", ")));
    }
    let mut add = |title: &str, text: &str| {
        lines.push(String::new());
        lines.push(markdown_data(title, &[], text));
    };
    add("Task", utf16::head(&input.task, 12_000));
    let messages = serde_json::to_string(&recent(&input.user_messages))?;
    add("My messages in this chat, oldest first", &messages);
    if let Some(result) = &input.result {
        add("The reply I see in the chat", utf16::tail(result, 10_000));
    }
    let areas: Vec<&TwinArea> = entries
        .iter()
        .filter_map(|entry| entry.candidate.area.as_ref())
        .collect();
    let index = area_index(&areas);
    add(
        "Library types",
        if index.is_empty() {
            "Empty so far."
        } else {
            &index
        },
    );
    let rules = everywhere(entries);
    if !rules.is_empty() {
        add("My rules for everything", &rules);
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests;
