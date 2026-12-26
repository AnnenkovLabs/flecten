//! What a line did, for the list of its activity, and how to take it back.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use fl_atlas::lines::{Book, DAY, Journal, LedgerKey, WatchRecord, render};
use fl_base::git::{GitCall, git_base_environment, run_git};
use fl_base::{BoxFuture, Error, Result, Serializer, prompt, time};
use fl_proto_services::lines::{LinesDecision, LinesJournalKind, LinesThread, LinesUndo};
use fl_proto_services::lines_acts::LinesAct;
use serde::Deserialize;
use serde_json::Value;
use tokio::time::Instant;

use crate::line::Line;
use crate::lock;

/// What the window says about an action, in the person's language.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub act: LinesAct,
    /// What it is about, when the source is not a name the person knows.
    pub title: Option<String>,
    /// Words of the action beside its name.
    pub note: Option<String>,
    pub project: Option<String>,
}

impl Shown {
    /// An action with nothing but its kind.
    pub fn new(act: LinesAct) -> Self {
        Self {
            act,
            title: None,
            note: None,
            project: None,
        }
    }
}

/// Writes an action into the journal; `undo` is what `undo` needs to take it back.
pub fn action<'a>(
    book: &'a Book,
    source: &'a str,
    reason: &'a str,
    undo: Option<LinesUndo>,
    shown: Shown,
) -> BoxFuture<'a, Result<()>> {
    Box::pin(async move {
        let saving = {
            let mut book = lock(book);
            let mut row = Journal::new(
                LinesJournalKind::Action,
                source,
                reason,
                LinesDecision::Silent,
            );
            row.entry.undo = undo;
            row.entry.act = Some(shown.act);
            row.entry.title = shown.title;
            row.entry.note = shown.note;
            row.entry.project = shown.project;
            book.entry(row)?;
            book.save(&[LedgerKey::Journal])
        };
        saving.await
    })
}

#[derive(Deserialize)]
#[serde(tag = "op", content = "data", rename_all = "lowercase")]
enum Change {
    Thread {
        id: String,
        previous: Option<Box<LinesThread>>,
    },
    Watch {
        id: String,
        previous: Option<Box<WatchRecord>>,
    },
    Apply {
        project: String,
        patch: String,
    },
}

fn refused() -> Error {
    Error::invalid("This action cannot be undone.")
}

/// Takes a patch out of the files again.
async fn revert(project: &str, patch: String) -> Result<()> {
    let mut environment = git_base_environment();
    environment.insert("GIT_TERMINAL_PROMPT".to_owned(), "0".into());
    environment.insert("GIT_OPTIONAL_LOCKS".to_owned(), "0".into());
    let args = ["apply", "-R", "--whitespace=nowarn", "-"];
    let call = GitCall {
        input: Some(patch.into_bytes()),
        deadline: Some(Instant::now() + Duration::from_secs(30)),
        ..GitCall::default()
    };
    let output = run_git(
        OsStr::new("git"),
        &args,
        Path::new(project),
        &environment,
        call,
    )
    .await;
    match output {
        Ok(output) if output.code == 0 && !output.timed_out => Ok(()),
        _ => Err(Error::invalid("The files changed since. Undo it by hand.")),
    }
}

async fn undo_now(line: &Line, entry_id: &str) -> Result<()> {
    let book = &line.book;
    let (source, reason, change) = {
        let book = lock(book);
        let entry = book
            .journal
            .iter()
            .find(|entry| entry.id == entry_id)
            .ok_or_else(refused)?;
        let undo = entry.undo.as_ref().ok_or_else(refused)?;
        let age = time::now_ms() - time::parse_iso(&entry.at).unwrap_or_default();
        if entry.undone == Some(true) || age > 7 * DAY {
            return Err(refused());
        }
        let undo = serde_json::to_value(undo).unwrap_or(Value::Null);
        let change: Change = fl_base::json::from_value(undo).map_err(|_| refused())?;
        (entry.source.clone(), entry.reason.clone(), change)
    };
    match change {
        Change::Thread { id, previous } => {
            let saving = {
                let mut book = lock(book);
                let at = book
                    .threads
                    .iter()
                    .position(|thread| thread.id == id)
                    .ok_or_else(|| Error::invalid(format!("Unknown thread: {id}")))?;
                match previous {
                    Some(previous) => book.threads[at] = *previous,
                    None => {
                        book.threads.remove(at);
                        book.channels.requested.retain(|key| *key != id);
                    }
                }
                book.save(&[LedgerKey::Threads, LedgerKey::Channels])
            };
            saving.await?;
        }
        Change::Watch { id, previous } => {
            let saving = {
                let mut book = lock(book);
                if let Some(scout) = book.scouts.get(&id) {
                    scout.abort.cancel();
                }
                let at = book.watches.iter().position(|watch| watch.id == id);
                if let Some(at) = at {
                    book.watches.remove(at);
                }
                if let Some(previous) = previous {
                    let at = at.unwrap_or(book.watches.len());
                    book.watches.insert(at, *previous);
                }
                book.save(&[LedgerKey::Watches])
            };
            saving.await?;
        }
        Change::Apply { project, patch } => revert(&project, patch).await?,
    }
    let saving = {
        let mut book = lock(book);
        if let Some(entry) = book.entry_mut(entry_id) {
            entry.entry.undone = Some(true);
        }
        let mut row = Journal::new(
            LinesJournalKind::Action,
            source,
            format!("Undone: {reason}"),
            LinesDecision::Silent,
        );
        let now = time::local_date_time(time::now_ms());
        row.entry.act = Some(LinesAct::Undone);
        row.background = false;
        row.notice = Some(render(
            &prompt!("lines/undone.md"),
            &[("action", &reason), ("time", &now)],
        ));
        book.entry(row)?;
        book.save(&[LedgerKey::Journal])
    };
    saving.await
}

/// Takes an action of the last seven days back and tells the line about it.
pub fn undo(line: Arc<Line>, entry_id: String) -> BoxFuture<'static, Result<()>> {
    static ONE_AT_A_TIME: LazyLock<Serializer> = LazyLock::new(Serializer::new);
    let signal = line.signal.clone();
    let work = async move { undo_now(&line, &entry_id).await };
    ONE_AT_A_TIME.run("lines.undo", Box::pin(work), &signal)
}
