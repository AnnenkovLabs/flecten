//! The chats of a project: listing, naming and deleting them, and keeping the list up to date.

use std::fs;
use std::path::Path;

use fl_base::fs::{create_dir_durable, rename_with_retry};
use fl_base::redact::Redactor;
use fl_base::strings::trim;
use fl_base::{Abort, BoxFuture, Error, Result, codes, hash, time};
use fl_events::event::TitleSource;
use fl_events::storage::{SessionListOptions, SessionSummary};
use fl_events::{Event, EventKind};
use fl_ports::DeletedSession;

use super::facts::{Fact, clean_title, new_summary};
use super::index::{Delta, SessionIndex, in_turn, mask, sort_sessions};
use super::moved::moved_chat;
use super::scan::{is_valid_session_id, session_ids};
use crate::session_scratch::archive_session_scratch;

/// Refuses an id that is not one plain name.
pub fn assert_session_id(id: &str) -> Result<()> {
    if is_valid_session_id(id) {
        return Ok(());
    }
    Err(Error::invalid("invalid session id"))
}

pub(crate) fn unknown_session(id: &str) -> Error {
    Error::new(codes::NOT_FOUND, format!("unknown session: {id}"))
}

fn ready<T: Send + 'static>(result: Result<T>) -> BoxFuture<'static, Result<T>> {
    Box::pin(std::future::ready(result))
}

/// Lists chats, the latest first. Chats that the index does not have yet are read from their
/// journals.
pub fn list_sessions(
    cwd: &Path,
    options: SessionListOptions,
) -> BoxFuture<'static, Result<Vec<SessionSummary>>> {
    in_turn(cwd, "session list", move |index| {
        let mut sessions = indexed_sessions(index)?;
        if let Some(query) = options
            .query
            .as_deref()
            .map(trim)
            .filter(|query| !query.is_empty())
        {
            let query = query.to_lowercase();
            sessions.retain(|session| {
                [
                    &session.id,
                    &session.title,
                    &session.project,
                    &session.last_prompt,
                ]
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
            });
        }
        let count =
            |value: Option<u64>| value.map(|value| usize::try_from(value).unwrap_or(usize::MAX));
        let page = sessions
            .into_iter()
            .skip(count(options.offset).unwrap_or(0))
            .take(count(options.limit).unwrap_or(usize::MAX));
        let redactor = Redactor::new(&[]);
        Ok(page
            .map(|mut session| {
                mask(&mut session, &redactor);
                // The index names the moved chats; their marks have the last word.
                if session.moved.is_some() {
                    session.moved = moved_chat(&index.sessions.join(&session.id));
                }
                session
            })
            .collect())
    })
}

fn indexed_sessions(index: &SessionIndex) -> Result<Vec<SessionSummary>> {
    let Some(mut sessions) = index.read() else {
        let mut scanned = index.scan_all()?;
        let _ = index.write(scanned.clone());
        sort_sessions(&mut scanned);
        return Ok(scanned);
    };
    let known: std::collections::HashSet<&str> =
        sessions.iter().map(|session| session.id.as_str()).collect();
    let mut missing = session_ids(&index.sessions)?;
    missing.retain(|id| !known.contains(id.as_str()));
    let found = index.scan_these(&missing)?;
    if !found.is_empty() {
        sessions.extend(found);
        let _ = index.write(sessions.clone());
    }
    sort_sessions(&mut sessions);
    Ok(sessions)
}

/// Reads, once, the journals of summaries written before they told what a chat waits for.
pub fn backfill_attention(cwd: &Path, abort: &Abort) -> BoxFuture<'static, Result<()>> {
    let (cwd, abort) = (cwd.to_owned(), abort.clone());
    Box::pin(async move {
        for session in list_sessions(&cwd, SessionListOptions::default()).await? {
            if session.attention.is_some() {
                continue;
            }
            abort.check()?;
            // One at a time: a running chat records its events in between.
            in_turn(&cwd, "session attention", move |index| {
                if let Some(SessionSummary {
                    attention: Some(attention),
                    ..
                }) = index.scan(&session.id)
                {
                    let attention = Some(attention);
                    index.defer(
                        &session.id,
                        Delta {
                            attention,
                            ..Delta::default()
                        },
                    );
                }
                Ok(())
            })
            .await?;
        }
        Ok(())
    })
}

/// Tells the list about an event that the journal already has. The change takes its place now.
pub fn record_session_event(cwd: &Path, event: &Event) -> BoxFuture<'static, Result<()>> {
    let Some(id) = event
        .session()
        .filter(|id| is_valid_session_id(id))
        .map(str::to_owned)
    else {
        return ready(Ok(()));
    };
    if matches!(
        event.kind,
        EventKind::HistoryEdited { .. } | EventKind::HistorySelected { .. }
    ) {
        return in_turn(cwd, "session index", move |index| {
            let Some(rescanned) = index.scan(&id) else {
                return Ok(());
            };
            let mut sessions = index.load()?;
            put(&mut sessions, rescanned);
            index.write(sessions)
        });
    }
    match Fact::of(event) {
        Some(fact) => in_turn(cwd, "session index", move |index| record(index, &id, &fact)),
        None => ready(Ok(())),
    }
}

fn record(index: &SessionIndex, id: &str, fact: &Fact) -> Result<()> {
    let now = time::now_iso();
    match fact {
        Fact::Message => {
            let updated_at = Some(now);
            index.defer(
                id,
                Delta {
                    messages: 1,
                    updated_at,
                    ..Delta::default()
                },
            );
            return Ok(());
        }
        // A closed question may wait; an opened one and an acceptance are written at once.
        Fact::Waiting(false) => {
            index.defer(
                id,
                Delta {
                    waiting: Some(false),
                    ..Delta::default()
                },
            );
            return Ok(());
        }
        _ => {}
    }
    let mut sessions = index.load()?;
    let known = sessions.iter_mut().find(|session| session.id == id);
    if matches!(fact, Fact::Waiting(_) | Fact::Accepted(_)) {
        let Some(attention) = known.and_then(|session| session.attention.as_mut()) else {
            return Ok(());
        };
        let before = *attention;
        fact.apply_attention(attention);
        return if *attention == before {
            Ok(())
        } else {
            index.write(sessions)
        };
    }
    match (known, fact) {
        (Some(session), fact) => {
            fact.apply(session);
            session.updated_at = now;
            if matches!(fact, Fact::Started(_)) {
                session.project.clone_from(&index.project);
            }
        }
        (None, Fact::Started(start)) => {
            let mut session = new_summary(id, &index.project, start, &now);
            fact.apply(&mut session);
            sessions.push(session);
        }
        (None, _) => return Ok(()),
    }
    index.write(sessions)
}

/// Replaces the summary with the same id, or adds it.
fn put(sessions: &mut Vec<SessionSummary>, session: SessionSummary) {
    match sessions.iter_mut().find(|known| known.id == session.id) {
        Some(known) => *known = session,
        None => sessions.push(session),
    }
}

/// The summary from the index, or from the journal for a chat it does not have.
pub(crate) fn session_record(index: &SessionIndex, id: &str) -> Result<SessionSummary> {
    let indexed = index.load()?.into_iter().find(|session| session.id == id);
    indexed
        .or_else(|| index.scan(id))
        .ok_or_else(|| unknown_session(id))
}

/// Adds or replaces one summary.
pub(crate) fn save_record(index: &SessionIndex, session: SessionSummary) -> Result<()> {
    let mut sessions = index.load()?;
    put(&mut sessions, session);
    index.write(sessions)
}

/// Changes the title of a chat. One of the model never replaces one of the user.
pub fn rename_session(
    cwd: &Path,
    id: &str,
    title: &str,
    source: TitleSource,
) -> BoxFuture<'static, Result<SessionSummary>> {
    let title = clean_title(title);
    if let Err(error) = assert_session_id(id) {
        return ready(Err(error));
    }
    if title.is_empty() {
        return ready(Err(Error::invalid("title is required")));
    }
    let id = id.to_owned();
    in_turn(cwd, "session rename", move |index| {
        let mut session = session_record(index, &id)?;
        if source == TitleSource::Auto && session.custom_title == Some(true) {
            return Ok(session);
        }
        Fact::Titled { title, source }.apply(&mut session);
        session.updated_at = time::now_iso();
        save_record(index, session.clone())?;
        Ok(session)
    })
}

/// Moves a chat with its scratch files to the trash of the project. Its journal must be closed.
pub fn delete_session(cwd: &Path, id: &str) -> BoxFuture<'static, Result<DeletedSession>> {
    if let Err(error) = assert_session_id(id) {
        return ready(Err(error));
    }
    let (project, id) = (cwd.to_owned(), id.to_owned());
    in_turn(cwd, "session delete", move |index| {
        let session = index.sessions.join(&id);
        if !session.is_dir() {
            return Err(unknown_session(&id));
        }
        let trash = index.sessions.with_file_name("trash");
        create_dir_durable(&trash, None)?;
        let mut target = trash.join(&id);
        if target.symlink_metadata().is_ok() {
            let suffix = hash::uuid();
            target = trash.join(format!("{id}-{}-{}", base36(time::now_ms()), &suffix[..8]));
        }
        rename_with_retry(&session, &target)?;
        // Retention counts from here, not from the last file of the chat.
        let archived =
            archive_session_scratch(&project, &id, &target).and_then(|()| touch(&target));

        let mut sessions = index.load()?;
        let before = sessions.len();
        sessions.retain(|session| session.id != id);
        if sessions.len() != before {
            index.write(sessions)?;
        }
        // The chat is gone either way, so the list must not keep it.
        archived?;
        let trash = target.to_string_lossy().into_owned();
        Ok(DeletedSession { id, trash })
    })
}

fn base36(number: i64) -> String {
    let mut rest = number.unsigned_abs();
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((rest % 36) as u32, 36).unwrap_or('0'));
        rest /= 36;
        if rest == 0 {
            return digits.into_iter().rev().collect();
        }
    }
}

/// Sets the time of a folder to now.
fn touch(folder: &Path) -> Result<()> {
    let mut options = fs::File::options();
    #[cfg(unix)]
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
        /// Without it Windows opens no folder.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    let now = std::time::SystemTime::now();
    let times = fs::FileTimes::new().set_accessed(now).set_modified(now);
    options
        .open(folder)
        .and_then(|folder| folder.set_times(times))
        .map_err(|error| Error::file("update", folder, error))
}
