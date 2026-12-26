//! The progress block of the line's comment, kept current while a delegated task runs.

use std::collections::HashMap;

use fl_base::{Result, time};
use fl_proto::task_progress::{
    TaskAttentionKind, TaskProgress, TaskProgressStatus, is_task_progress_settled,
    project_task_progress,
};

use crate::hub::Hub;
use crate::lock;
use crate::store::{Binding, CommentRecord, thread_key};

const CELLS: usize = 20;

fn attention(kind: TaskAttentionKind) -> &'static str {
    match kind {
        TaskAttentionKind::Approval => "Waiting for approval",
        TaskAttentionKind::Question => "Waiting for an answer",
        TaskAttentionKind::Retrying => "Retrying",
        TaskAttentionKind::CheckFailed => "A check failed",
        TaskAttentionKind::Failing => "Something keeps failing",
        TaskAttentionKind::Looping => "Going in circles",
        TaskAttentionKind::Repairing => "Repairing",
        TaskAttentionKind::Revising => "Revising",
    }
}

/// The block under the line's reply. Every number comes from Flecten's own task progress.
pub fn render_block(title: &str, line: &str, progress: &TaskProgress, now: i64) -> String {
    use TaskProgressStatus::{Complete, Failed, Stopped, Unverified};
    let view = project_task_progress(progress, now);
    let filled = ((f64::from(view.percent) / 5.0).round() as usize).min(CELLS);
    let bar = "█".repeat(filled) + &"░".repeat(CELLS - filled);
    let reason = progress.attention.map(|a| attention(a.kind));
    let count = progress
        .detail
        .and_then(|d| Some((d.done, d.total.filter(|total| *total > 0)?)))
        .map_or_else(String::new, |(done, total)| format!(" ({done} of {total})"));
    let label = match progress.status {
        Complete => String::new(),
        Unverified => "Not verified".to_owned(),
        Stopped | Failed => {
            let word = if progress.status == Stopped {
                "Stopped"
            } else {
                "Failed"
            };
            [Some(word), reason]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
        }
        _ => match (reason, &progress.step) {
            (Some(reason), _) => reason.to_owned(),
            (None, Some(step)) if !step.is_empty() => format!("{step}{count}"),
            _ => String::new(),
        },
    };
    let eta = view
        .eta
        .filter(|_| !is_task_progress_settled(progress.status))
        .map_or_else(String::new, |eta| {
            format!(
                "about {} min left",
                (eta.high_ms / 60_000.0).ceil().max(1.0)
            )
        });
    let mark = if progress.status == Complete {
        "✓ "
    } else {
        ""
    };
    let tail: Vec<_> = [label, eta].into_iter().filter(|s| !s.is_empty()).collect();
    let state = format!("[{bar}] {}%  {}", view.percent, tail.join(" · "));
    format!("{mark}{title} · {line}\n{}", state.trim_end())
}

struct Shown {
    at: i64,
    percent: u8,
    label: String,
}

#[derive(Default)]
pub(crate) struct ProgressState {
    highest: HashMap<String, u64>,
    shown: HashMap<String, Shown>,
}

impl Hub {
    pub(crate) async fn update_progress(
        &self,
        project: &str,
        session_id: &str,
        progress: TaskProgress,
    ) -> Result<()> {
        let bind = self
            .app
            .store
            .data()
            .binds
            .get(&format!("{project}/{session_id}"))
            .cloned();
        let Some(bind) = bind else { return Ok(()) };
        let id = format!("{project}/{session_id}/{}", progress.task_id);
        {
            let mut state = lock(&self.progress);
            if state
                .highest
                .get(&id)
                .is_some_and(|seen| *seen >= progress.revision)
            {
                return Ok(());
            }
            state.highest.insert(id, progress.revision);
        }
        // The line may have been removed since.
        let Ok(line) = self.home()?.find(&bind.line_id) else {
            return Ok(());
        };
        let (title, name) = {
            let book = lock(&line.book);
            let task = book.tasks.iter().find(|t| t.session_id == session_id);
            let title = task.map_or_else(|| "Task".to_owned(), |t| t.title.clone());
            (title, book.line.name.clone())
        };
        let now = time::now_ms();
        let key = thread_key(&bind.repo, bind.number);
        let settled = is_task_progress_settled(progress.status);
        {
            let mut data = self.app.store.data();
            let record = data
                .comments
                .entry(key.clone())
                .or_insert_with(|| CommentRecord {
                    line_id: bind.line_id.clone(),
                    ..CommentRecord::default()
                });
            record.block = render_block(&title, &name, &progress, now);
            record.settled = settled;
            record.updated_at = Some(now);
        }
        let view = project_task_progress(&progress, now);
        let label = format!(
            "{}{}{}",
            progress.attention.map_or("", |a| a.kind.as_str()),
            progress.status.as_str(),
            progress.step.as_deref().unwrap_or_default()
        );
        {
            let mut state = lock(&self.progress);
            let last = state.shown.get(&key);
            let moved = last
                .is_none_or(|last| view.percent.abs_diff(last.percent) >= 5 || label != last.label);
            let soon = last.is_some_and(|last| now - last.at < 20_000);
            if !settled && (!moved || soon) {
                return Ok(());
            }
            let shown = Shown {
                at: now,
                percent: view.percent,
                label,
            };
            state.shown.insert(key, shown);
        }
        // The next change writes the block again.
        let _ = self.refresh_comment(&bind.repo, bind.number).await;
        Ok(())
    }

    /// A queued task got its real session when it started: its bind follows it. Tells whether there
    /// was one.
    pub(crate) fn move_bind(&self, project: &str, from: &str, to: &str) -> bool {
        let mut data = self.app.store.data();
        let Some(bind) = data.binds.shift_remove(&format!("{project}/{from}")) else {
            return false;
        };
        data.binds.insert(format!("{project}/{to}"), bind);
        true
    }

    /// A task delegated during a GitHub turn reports its progress into that thread's comment, which
    /// starts a fresh bar.
    pub(crate) async fn bind(&self, line_id: &str, project: &str, session_id: &str) -> Result<()> {
        let line = self.home()?.find(line_id)?;
        let Some(origin) = self.origin_of(&line) else {
            return Ok(());
        };
        let key = thread_key(&origin.repo, origin.number);
        {
            let mut data = self.app.store.data();
            data.binds.insert(
                format!("{project}/{session_id}"),
                Binding {
                    repo: origin.repo,
                    number: origin.number,
                    line_id: line_id.to_owned(),
                },
            );
            if let Some(record) = data.comments.get_mut(&key) {
                record.block.clear();
                record.settled = false;
                record.wrapped = false;
                record.updated_at = Some(time::now_ms());
            }
        }
        lock(&self.progress).shown.remove(&key);
        self.app.store.save().await
    }
}
