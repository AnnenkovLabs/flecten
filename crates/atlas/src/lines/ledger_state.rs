//! What the window sees of a line.

use fl_base::{Result, utf16};
use fl_proto_services::lines::{
    LinesActivity, LinesJournalEntry, LinesLineState, LinesTaskState, LinesUndo, LinesWaitingOn,
};
use serde_json::Value;

use super::ledger::Ledger;
use super::records::{Journal, check};

const SHOWN: usize = 200;

fn folder(project: &str) -> &str {
    project
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(project)
}

/// A row as the window gets it: one for each delivered message of the turn.
fn shown(entry: &Journal) -> Vec<LinesJournalEntry> {
    let mut row = entry.entry.clone();
    if let Some(undo) = &mut row.undo {
        *undo = LinesUndo {
            op: std::mem::take(&mut undo.op),
            data: Some(Value::Null),
        };
    }
    let calls: Vec<_> = entry
        .says
        .iter()
        .filter(|say| say.result.delivered)
        .collect();
    if calls.len() < 2 {
        return vec![row];
    }
    calls
        .iter()
        .enumerate()
        .map(|(index, say)| {
            let mut row = row.clone();
            if index > 0 {
                row.id = format!("{}:{}", entry.id, say.id);
            }
            row.tool_call_id = Some(say.id.clone());
            row
        })
        .collect()
}

impl Ledger {
    fn activity(&self) -> (LinesActivity, Option<String>) {
        if let Some(current) = self.current() {
            let doing = if current.background {
                "Thinking"
            } else {
                "Answering you"
            };
            return (LinesActivity::Thinking, Some(doing.into()));
        }
        let asks = |state| {
            matches!(
                state,
                LinesTaskState::WaitingAnswer | LinesTaskState::WaitingApproval
            )
        };
        if let Some(task) = self.tasks.iter().find(|task| asks(task.state)) {
            let doing = format!("Waiting for your answer in {}", folder(&task.project));
            return (LinesActivity::Waiting, Some(doing));
        }
        let person = Some(LinesWaitingOn::Person);
        if let Some(thread) = self.open().find(|thread| thread.waiting_on == person) {
            let doing = format!("Waiting for you: {}", thread.title);
            return (LinesActivity::Waiting, Some(doing));
        }
        let scouts = self
            .scouts
            .values()
            .map(|scout| format!("Checking {}", scout.title));
        let running = self
            .tasks
            .iter()
            .filter(|task| task.state == LinesTaskState::Running)
            .map(|task| format!("Working in {}: {}", folder(&task.project), task.title));
        let working: Vec<_> = scouts.chain(running).collect();
        if let Some(first) = working.first() {
            let extra = match working.len() {
                1 => String::new(),
                count => format!(" and {} more", count - 1),
            };
            let doing = utf16::head(first, 120 - extra.len().min(120));
            return (LinesActivity::Working, Some(format!("{doing}{extra}")));
        }
        let failed = self
            .tasks
            .iter()
            .find(|task| {
                task.state == LinesTaskState::Failed
                    && self
                        .open()
                        .any(|open| task.thread_id.as_ref() == Some(&open.id))
            })
            .map(|task| &task.title);
        let stuck = || {
            self.watches
                .iter()
                .find(|watch| watch.failures >= 3)
                .map(|watch| &watch.watch.title)
        };
        match failed.or_else(stuck) {
            Some(title) => (LinesActivity::Blocked, Some(format!("Blocked: {title}"))),
            None => (LinesActivity::Idle, None),
        }
    }

    /// The line as the window shows it; `paused` is the pause of all lines.
    pub fn state(&self, paused: bool) -> Result<LinesLineState> {
        let (activity, doing) = self.activity();
        let recent = &self.journal[self.journal.len().saturating_sub(SHOWN)..];
        let journal = recent.iter().rev().flat_map(shown).take(SHOWN).collect();
        check(LinesLineState {
            line: self.line.clone(),
            session_id: self.session_id.clone(),
            paused: paused || self.channels.paused,
            unread: self.channels.unread,
            activity,
            doing: doing.map(|doing| utf16::head(&doing, 120).to_owned()),
            tasks: self.tasks.clone(),
            threads: self.threads.clone(),
            watches: self
                .watches
                .iter()
                .map(|record| record.watch.clone())
                .collect(),
            journal,
            reactions: self
                .journal
                .iter()
                .filter_map(|entry| Some((entry.id.clone(), entry.reaction.clone()?)))
                .filter(|(_, emoji)| !emoji.is_empty())
                .collect(),
            digest: self
                .digest
                .iter()
                .map(|record| record.item.clone())
                .collect(),
            proposals: self.channels.proposals.clone(),
        })
    }
}
