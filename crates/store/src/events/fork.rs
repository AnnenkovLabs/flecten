//! Copies a chat, whole or up to a point, into a new one that goes its own way.

use std::fs::{self, File};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::Path;

use fl_base::fs::{create_dir_durable, rename_with_retry, sync_directory};
use fl_base::paths::session_paths;
use fl_base::redact::Redactor;
use fl_base::{BoxFuture, Error, Result, hash, task, time};
use fl_events::RunStopReason;
use fl_events::storage::{ForkSessionOptions, SessionSummary};

use super::facts::clean_title;
use super::fork_lines::{
    ForkEvent, ForkPaths, ForkRow, closing_lines, cutoff, read_rows, rewrite_line, worker_folder,
};
use super::index::in_turn;
use super::lines::each_line;
use super::sessions::{assert_session_id, save_record, session_record};
use crate::pages::copy_page_archive;

/// Copies a chat with its files and gives the summary of the copy.
pub fn fork_session(
    cwd: &Path,
    source_id: &str,
    options: ForkSessionOptions,
) -> BoxFuture<'static, Result<SessionSummary>> {
    let (cwd, source_id) = (cwd.to_owned(), source_id.to_owned());
    let fork = async move {
        assert_session_id(&source_id)?;
        if options.turn == Some(0) {
            return Err(Error::invalid("turn must be a positive integer"));
        }
        let id = source_id.clone();
        let source = in_turn(&cwd, "session fork", move |index| {
            session_record(index, &id)
        })
        .await?;

        let id = hash::new_id("s_fork");
        let paths = ForkPaths {
            source: session_paths(&cwd, &source_id)?,
            target: session_paths(&cwd, &id)?,
        };
        let title = options
            .title
            .as_deref()
            .map(clean_title)
            .unwrap_or_default();
        let (target_id, source_title) = (id.clone(), source.title.clone());
        let copied = task::blocking(
            "session copy",
            Box::new(move || {
                let copied = copy_session(&paths, &target_id, &source_id, &options);
                if copied.is_err() {
                    // Half a copy must not show up as a chat.
                    let _ = fs::remove_dir_all(&paths.target.session);
                    let _ = fs::remove_dir_all(worker_folder(&paths.target.session));
                }
                copied
            }),
        );
        let message_count = copied.await?;

        let now = time::now_iso();
        let title = if title.is_empty() {
            let title = format!("{source_title} (fork)");
            fl_base::utf16::head(&title, 72).to_owned()
        } else {
            title
        };
        in_turn(&cwd, "session index", move |index| {
            let project = if source.project.is_empty() {
                index.project.clone()
            } else {
                source.project
            };
            let summary = SessionSummary {
                id,
                title,
                custom_title: None,
                project,
                created_at: now.clone(),
                updated_at: now,
                stop_reason: Some(RunStopReason::End),
                running: None,
                interrupted: None,
                message_count,
                tokens: None,
                last_prompt: source.last_prompt,
                started_by: None,
                attention: None,
                moved: None,
            };
            save_record(index, summary.clone())?;
            Ok(summary)
        })
        .await
    };
    task::detached("session fork", Box::pin(fork))
}

/// Writes the files of the copy and gives the number of its answers.
fn copy_session(
    paths: &ForkPaths,
    id: &str,
    source_id: &str,
    options: &ForkSessionOptions,
) -> Result<u64> {
    let ForkPaths { source, target } = paths;
    let mut rows = read_rows(&source.events)?;
    if rows.is_empty() {
        return Err(Error::invalid(format!("session {source_id} has no events")));
    }
    let cutoff = cutoff(&rows, options, source_id)?;
    rows.retain(|row| row.seq <= cutoff && row.event != ForkEvent::SessionFinished);
    if rows.is_empty() {
        return Err(Error::invalid(format!(
            "nothing to fork from session {source_id}"
        )));
    }

    create_dir_durable(&target.session, None)?;
    // Events name attachments, so those come first.
    copy_files(&source.attachments, &target.attachments)?;
    write_events(paths, &rows, id, source_id)?;
    copy_files(&source.logs, &target.logs)?;

    let last_page = |page: fn(ForkEvent) -> Option<u64>| {
        rows.iter()
            .filter_map(|row| page(row.event))
            .max()
            .unwrap_or(0)
    };
    let own_page = last_page(|event| match event {
        ForkEvent::Compacted { page } => Some(page),
        _ => None,
    });
    copy_page_archive(source, target, own_page)?;
    let worker_page = last_page(|event| match event {
        ForkEvent::WorkerCompacted { page } => Some(page),
        _ => None,
    });
    if worker_page > 0 {
        let source = session_paths(&source.root, &format!("{source_id}_worker"))?;
        let target = session_paths(&target.root, &format!("{id}_worker"))?;
        copy_page_archive(&source, &target, worker_page)?;
        copy_files(&source.logs, &target.logs)?;
    }
    let answers = rows
        .iter()
        .filter(|row| row.event == ForkEvent::MessageFinished);
    Ok(answers.count() as u64)
}

/// Streams the kept lines into the journal of the copy, which appears whole or not at all.
fn write_events(paths: &ForkPaths, rows: &[ForkRow], id: &str, source_id: &str) -> Result<()> {
    let target = &paths.target;
    let temp = target.session.join(".events.jsonl.tmp");
    let fail = |error| Error::file("write", &target.events, error);
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = BufWriter::new(options.open(&temp).map_err(fail)?);

    let redactor = Redactor::new(&[]);
    let mut wanted = rows.iter().peekable();
    each_line(&paths.source.events, &mut |line, bytes| {
        let Some(row) = wanted.next_if(|row| row.line == line) else {
            return Ok(());
        };
        if let Some(text) = rewrite_line(bytes, row, paths, id) {
            writeln!(file, "{}", redactor.string(&text)).map_err(fail)?;
        }
        Ok(())
    })?;
    for envelope in closing_lines(rows, id, source_id) {
        writeln!(file, "{}", serde_json::to_string(&envelope)?).map_err(fail)?;
    }
    let file = file
        .into_inner()
        .map_err(|error| fail(error.into_error()))?;
    file.sync_all().map_err(fail)?;
    drop(file);
    rename_with_retry(&temp, &target.events)?;
    sync_directory(&target.session)
}

/// Copies a folder with its files; a missing one is empty. Links are left out: this program makes
/// none here.
fn copy_files(source: &Path, target: &Path) -> Result<()> {
    let fail = |error| Error::file("copy", source, error);
    let entries = match fs::read_dir(source) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(fail(error)),
    };
    create_dir_durable(target, None)?;
    for entry in entries {
        let entry = entry.map_err(fail)?;
        let (from, to) = (entry.path(), target.join(entry.file_name()));
        let kind = entry.file_type().map_err(fail)?;
        if kind.is_dir() {
            copy_files(&from, &to)?;
        } else if kind.is_file() {
            fs::copy(&from, &to).map_err(|error| Error::file("copy", &from, error))?;
        }
    }
    Ok(())
}
