//! What a schedule becomes when it is saved, starts and ends.

use fl_base::hash::uuid;
use fl_base::time::{iso, parse_iso};
use fl_base::{Error, Result};
use fl_proto_services::schedule::{
    ScheduleEntry, ScheduleLastRun, ScheduleOutcome, SchedulePause, SchedulePauseReason,
    ScheduleSave, ScheduleView, ScheduleWhen,
};

use super::cron::{Cron, describe};

const MAX_ENTRIES: usize = 100;
const MAX_FAILURES: u64 = 3;

fn cron_after(expression: &str, after: i64) -> Result<String> {
    let next = Cron::parse(expression)?.next(after);
    next.map(iso)
        .ok_or_else(|| Error::invalid(format!("cron \"{expression}\" never happens.")))
}

/// When the entry is to run next.
pub(crate) fn planned(entry: &ScheduleEntry) -> Option<i64> {
    entry.next_run.as_deref().and_then(parse_iso)
}

/// The entry with its time ready to be put into words.
pub(crate) fn view_of(entry: ScheduleEntry) -> ScheduleView {
    let when = match &entry.cron {
        Some(cron) => describe(cron).unwrap_or_else(|_| ScheduleWhen::Cron {
            expression: cron.clone(),
        }),
        None => {
            let at = entry.at.clone().or_else(|| entry.next_run.clone());
            ScheduleWhen::Once {
                at: at.unwrap_or_default(),
            }
        }
    };
    ScheduleView { entry, when }
}

/// The moment of `at`, which has to be ahead.
fn moment(at: &str, now: i64) -> Result<i64> {
    let at = parse_iso(at).ok_or_else(|| Error::invalid("at needs an ISO time with an offset"))?;
    if at <= now {
        return Err(Error::invalid("at is in the past. Give a later time."));
    }
    Ok(at)
}

fn created(input: ScheduleSave, now: i64) -> Result<ScheduleEntry> {
    let (Some(title), Some(prompt), Some(chat)) = (input.title, input.prompt, input.session_id)
    else {
        return Err(Error::invalid("title, prompt and sessionId are required."));
    };
    let at = match (&input.cron, &input.at) {
        (Some(_), None) => None,
        (None, Some(at)) => Some(iso(moment(at, now)?)),
        _ => return Err(Error::invalid("Give either cron or at.")),
    };
    let next_run = match &input.cron {
        Some(cron) => Some(cron_after(cron, now)?),
        None => at.clone(),
    };
    Ok(ScheduleEntry {
        id: format!("sch_{}", &uuid()[..8]),
        title,
        prompt,
        cron: input.cron,
        at,
        new_chat: input.new_chat.unwrap_or(false),
        wake: input.wake.unwrap_or(false),
        chat,
        model: input.model,
        enabled: input.enabled.unwrap_or(true),
        failures: 0,
        paused: None,
        last_run: None,
        next_run,
    })
}

fn changed(entry: &ScheduleEntry, input: ScheduleSave, now: i64) -> Result<ScheduleEntry> {
    if input.cron.is_some() && input.at.is_some() {
        return Err(Error::invalid("Give either cron or at."));
    }
    let at = input.at.as_deref().map(|at| moment(at, now)).transpose()?;
    let resumed = input.enabled == Some(true) && !entry.enabled;
    let again = input.cron.is_some() || at.is_some() || resumed;
    let mut next = entry.clone();
    next.title = input.title.unwrap_or(next.title);
    next.prompt = input.prompt.unwrap_or(next.prompt);
    next.model = input.model.or(next.model);
    next.new_chat = input.new_chat.unwrap_or(next.new_chat);
    next.enabled = input.enabled.unwrap_or(next.enabled);
    if let Some(cron) = input.cron {
        (next.cron, next.at) = (Some(cron), None);
    }
    if let Some(at) = at {
        (next.cron, next.at) = (None, Some(iso(at)));
    }
    if again {
        next.failures = 0;
        next.paused = None;
        // Resuming a one-time entry that was missed runs it right away.
        next.next_run = Some(match &next.cron {
            Some(cron) => cron_after(cron, now)?,
            None => iso(next
                .at
                .as_deref()
                .and_then(parse_iso)
                .unwrap_or(now)
                .max(now)),
        });
    }
    Ok(next)
}

/// The list after `schedules.save`, and the entry that was saved.
pub(crate) fn saved(
    mut entries: Vec<ScheduleEntry>,
    input: ScheduleSave,
    now: i64,
) -> Result<(ScheduleEntry, Vec<ScheduleEntry>)> {
    if let Some(id) = &input.id {
        let Some(current) = entries.iter_mut().find(|entry| entry.id == *id) else {
            return Err(unknown(id));
        };
        *current = changed(current, input, now)?;
        return Ok((current.clone(), entries));
    }
    let entry = created(input, now)?;
    if entry.wake {
        // A chat waits for one thing at a time: a new wake-up replaces the old one.
        entries.retain(|item| !item.wake || item.chat != entry.chat);
    }
    if entries.len() >= MAX_ENTRIES {
        return Err(Error::invalid("Too many schedules. Delete some first."));
    }
    entries.push(entry.clone());
    Ok((entry, entries))
}

pub(crate) fn unknown(id: &str) -> Error {
    Error::invalid(format!("Unknown schedule: {id}. Use schedule_list."))
}

/// Stops an entry that failed too often in a row.
fn checked(mut entry: ScheduleEntry, detail: &str) -> ScheduleEntry {
    if entry.failures >= MAX_FAILURES {
        entry.enabled = false;
        let detail = Some(detail.to_owned());
        entry.paused = Some(SchedulePause {
            reason: SchedulePauseReason::Failures,
            detail,
        });
    }
    entry
}

/// More than a week late: a repeating entry moves on, a one-time entry waits for the user.
pub(crate) fn missed(mut entry: ScheduleEntry, now: i64) -> Result<ScheduleEntry> {
    entry.next_run = entry
        .cron
        .as_deref()
        .map(|cron| cron_after(cron, now))
        .transpose()?;
    if entry.cron.is_none() {
        entry.enabled = false;
        entry.paused = Some(SchedulePause {
            reason: SchedulePauseReason::Missed,
            detail: None,
        });
    }
    Ok(entry)
}

/// The entry once its run started in `chat`.
pub(crate) fn started(mut entry: ScheduleEntry, chat: &str, now: i64) -> Result<ScheduleEntry> {
    // A run asked for early leaves the planned time in place.
    let early = planned(&entry).is_some_and(|at| at > now);
    entry.next_run = match &entry.cron {
        Some(_) if early => entry.next_run,
        Some(cron) => Some(cron_after(cron, now)?),
        None => None,
    };
    let (at, chat, outcome) = (iso(now), chat.to_owned(), ScheduleOutcome::Running);
    entry.last_run = Some(ScheduleLastRun { at, chat, outcome });
    Ok(entry)
}

/// The entry after its run, or nothing for a one-time entry that ran.
pub(crate) fn finished(
    mut entry: ScheduleEntry,
    outcome: ScheduleOutcome,
    detail: &str,
) -> Option<ScheduleEntry> {
    let Some(last) = &mut entry.last_run else {
        return Some(entry);
    };
    // Unless it got a new time meanwhile, a one-time entry is over.
    if entry.at.is_some() && entry.next_run.is_none() {
        return None;
    }
    last.outcome = outcome;
    match outcome {
        ScheduleOutcome::Failed => entry.failures += 1,
        ScheduleOutcome::Done => entry.failures = 0,
        _ => {}
    }
    Some(checked(entry, detail))
}

/// The entry after its run did not start.
pub(crate) fn not_started(mut entry: ScheduleEntry, detail: &str) -> ScheduleEntry {
    entry.failures += 1;
    checked(entry, detail)
}

/// What a restart leaves of the entries: a one-time entry that was running has run, others say so.
pub(crate) fn recovered(entries: Vec<ScheduleEntry>) -> Vec<ScheduleEntry> {
    let entries = entries.into_iter().filter_map(|mut entry| {
        let once = entry.at.is_some() && entry.next_run.is_none();
        match &mut entry.last_run {
            Some(last) if last.outcome == ScheduleOutcome::Running => {
                last.outcome = ScheduleOutcome::Interrupted;
                (!once).then_some(entry)
            }
            _ => Some(entry),
        }
    });
    entries.collect()
}
