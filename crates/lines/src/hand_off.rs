//! Giving a thread with its tasks to another line.

use std::sync::Arc;

use fl_atlas::lines::{Journal, Ledger, LedgerKey};
use fl_base::{BoxFuture, Error, Result, time, utf16};
use fl_proto_services::lines::{
    LinesDecision, LinesJournalKind, LinesSourceKind, LinesTask, LinesThread, LinesTrust,
};
use fl_proto_services::lines_acts::LinesAct;

use crate::line::Line;
use crate::lock;
use crate::tasks::in_scope;
use crate::wake::Wake;

const NOTES_MAX: usize = 6000;
const HISTORY: usize = 10;

fn belongs(thread: &LinesThread, task: &LinesTask) -> bool {
    task.thread_id.as_ref() == Some(&thread.id)
        || thread
            .task
            .as_ref()
            .is_some_and(|own| own.project == task.project && own.session_id == task.session_id)
}

/// The last things said about the thread.
fn history(book: &Ledger, thread: &LinesThread) -> Vec<String> {
    let id = &thread.id;
    let mut lines = Vec::new();
    for entry in &book.journal {
        let says: Vec<_> = entry
            .says
            .iter()
            .filter(|say| say.args.threads.contains(id))
            .collect();
        let source = &thread.source;
        let about = !says.is_empty()
            || entry.thread_id.as_ref() == Some(id)
            || (source.kind == LinesSourceKind::Message && source.reference == entry.entry.id);
        let text = entry.text.as_ref().filter(|text| !text.is_empty());
        if let Some(text) = text.filter(|_| about && entry.origin.is_some()) {
            lines.push(format!("Person: {text}"));
        }
        let name = &book.line.name;
        lines.extend(says.iter().map(|say| format!("{name}: {}", say.args.text)));
    }
    lines.split_off(lines.len().saturating_sub(HISTORY))
}

impl Line {
    /// Moves the thread `id` with its tasks to the line `to` and wakes that line with `note`.
    pub(crate) fn hand_off(
        self: &Arc<Self>,
        id: String,
        to: String,
        note: String,
    ) -> BoxFuture<'static, Result<()>> {
        let line = self.clone();
        Box::pin(async move {
            let target = line.home.find(&to)?;
            if target.id == line.id {
                return Err(Error::invalid("Choose another line."));
            }
            let (receiver, taken) = {
                let next = lock(&target.book);
                let taken = next.threads.iter().any(|thread| thread.id == id);
                (next.line.clone(), taken)
            };
            if taken {
                return Err(Error::invalid(
                    "The receiving line already has this thread.",
                ));
            }
            let (source, entry_id, thread, tasks, requested, history, saving) = {
                let mut book = lock(&line.book);
                let mut thread = book.thread(&id)?.clone();
                let (tasks, left): (Vec<_>, Vec<_>) = book
                    .tasks
                    .iter()
                    .cloned()
                    .partition(|task| belongs(&thread, task));
                let own = thread.task.iter().map(|task| &task.project);
                for project in tasks.iter().map(|task| &task.project).chain(own) {
                    if !in_scope(&receiver, project) {
                        let name = &receiver.name;
                        return Err(Error::invalid(format!(
                            "{name} does not work in {project}."
                        )));
                    }
                }
                let history = history(&book, &thread);
                let source = book.line.name.clone();
                let day = time::local_date(time::now_ms());
                let handed = format!("Handed over by {source} on {day}: {note}");
                let notes = match thread.notes.is_empty() {
                    true => handed,
                    false => format!("{}\n{handed}", thread.notes),
                };
                thread.notes = utf16::tail(&notes, NOTES_MAX).to_owned();
                thread.updated_at = time::now_iso();
                thread.handed_from = Some(source.clone());
                let mut row = Journal::new(
                    LinesJournalKind::Thread,
                    thread.title.as_str(),
                    format!("Handed over to {}", receiver.name),
                    LinesDecision::Silent,
                );
                row.entry.act = Some(LinesAct::ThreadHanded);
                row.entry.note = Some(receiver.name.clone());
                row.thread_id = Some(id.clone());
                let entry = book.entry(row)?;
                book.threads.retain(|other| other.id != id);
                book.tasks = left;
                let requested = book.channels.requested.contains(&id);
                book.channels.requested.retain(|key| *key != id);
                let saving = book.save(&[
                    LedgerKey::Threads,
                    LedgerKey::Tasks,
                    LedgerKey::Channels,
                    LedgerKey::Journal,
                ]);
                let entry_id = entry.entry.id;
                (source, entry_id, thread, tasks, requested, history, saving)
            };
            // A task that waits for its computer has to start from the new line.
            let sessions: Vec<_> = tasks.iter().map(|task| task.session_id.clone()).collect();
            let queued = line.tasks.take_queued(&sessions);
            let moves = !queued.is_empty();
            target.tasks.add_queued(queued);
            let received = {
                let mut next = lock(&target.book);
                next.threads.push(thread);
                if requested {
                    next.channels.requested.push(id.clone());
                }
                next.tasks.extend(tasks.into_iter().map(|task| LinesTask {
                    thread_id: Some(id.clone()),
                    ..task
                }));
                next.save(&[LedgerKey::Threads, LedgerKey::Tasks, LedgerKey::Channels])
            };
            for session in &sessions {
                line.home.inbox.transfer(session, &target.id);
            }
            // The receiver first: after a crash between the two a thread is there twice, not lost.
            received.await?;
            if moves {
                target.tasks.save_queue().await?;
                line.tasks.save_queue().await?;
            }
            saving.await?;
            let mut body = vec![note];
            body.extend(history);
            let wake = Wake {
                thread_id: Some(id),
                reason: Some("handed over".to_owned()),
                ..Wake::new(
                    LinesJournalKind::Thread,
                    source,
                    LinesTrust::Peer,
                    entry_id,
                    body.join("\n\n"),
                )
            };
            target.background(target.event(wake));
            Ok(())
        })
    }
}
