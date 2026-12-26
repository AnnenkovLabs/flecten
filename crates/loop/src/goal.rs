//! What the run does with its goal.

use std::sync::{Arc, Mutex};

use fl_base::prompt;
use fl_base::strings::trim;
use fl_events::ToolResult;
use fl_events::todo::TodoItem;
use fl_ports::DoneReport;
use fl_prompt::goal::{GoalEvidence, GoalState, GoalStatus};
use serde::Deserialize;
use serde_json::Value;

use crate::parts::lock;

/// The goal of a run, or nothing.
#[derive(Clone, Default)]
pub(crate) struct RunGoal(pub Option<Arc<Mutex<GoalState>>>);

/// What a turn can add to.
pub(crate) struct GoalMark {
    evidence: usize,
    criteria: Vec<String>,
}

impl RunGoal {
    pub fn with<T>(&self, act: impl FnOnce(&mut GoalState) -> T) -> Option<T> {
        self.0.as_ref().map(|goal| act(&mut lock(goal)))
    }

    pub fn remaining(&self) -> Vec<String> {
        self.with(|goal| goal.remaining_criteria())
            .unwrap_or_default()
    }

    /// Ends work on the goal, unless it ended already.
    pub fn block(&self, reason: &str) {
        self.with(|goal| {
            if goal.status == GoalStatus::Active {
                goal.mark_blocked(Some(reason.to_owned()));
            }
        });
    }

    pub fn mark_done(&self, done: &DoneReport) {
        self.with(|goal| {
            let filled = |text: &&String| !trim(text).is_empty();
            // Neither is blank or names a criterion, so nothing of it can be refused.
            let _ = goal.mark_met(
                Some(&done.summary)
                    .filter(filled)
                    .map(|text| evidence(text)),
            );
            for item in done.evidence.iter().filter(filled) {
                if !goal.evidence.contains(item) {
                    let _ = goal.add_evidence(evidence(item));
                }
            }
        });
    }

    /// The model said that it is done and was sent back to work.
    pub fn reopen(&self) {
        self.with(|goal| {
            if goal.status == GoalStatus::Met {
                goal.reopen();
            }
        });
    }

    pub fn mark(&self) -> Option<GoalMark> {
        self.with(|goal| GoalMark {
            evidence: goal.evidence.len(),
            criteria: goal.criteria.clone(),
        })
    }

    pub fn has_progressed(&self, before: &GoalMark) -> bool {
        let has_progressed = |goal: &mut GoalState| {
            goal.evidence.len() > before.evidence || goal.criteria != before.criteria
        };
        self.with(has_progressed).unwrap_or_default()
    }

    /// The reminder with what is still open.
    pub fn reminder(&self) -> String {
        let mut lines = vec![prompt!("loop/continue-goal.md", trim).to_string()];
        let remaining = self.remaining().into_iter().enumerate();
        lines.extend(remaining.map(|(index, criterion)| format!("{}. {criterion}", index + 1)));
        lines.join("\n")
    }
}

fn evidence(text: &str) -> GoalEvidence {
    GoalEvidence::from(text)
}

/// The checklist of a result that changed it.
pub(crate) fn todos_of(result: &ToolResult) -> Option<Vec<TodoItem>> {
    let data = result.data.as_ref()?;
    let is = |key: &str, value: &str| data.get(key).and_then(Value::as_str) == Some(value);
    if !is("kind", "todo") || is("op", "list") {
        return None;
    }
    let lists = ["items", "todos"].iter().filter_map(|key| data.get(*key));
    let list = lists.into_iter().find(|list| list.is_array())?;
    Vec::deserialize(list).ok()
}

/// What the model reported with the `done` tool.
pub(crate) fn done_of(result: &ToolResult) -> Option<DoneReport> {
    let data = result
        .data
        .as_ref()
        .filter(|_| result.terminate == Some(true))?;
    if data.get("kind")? != "done" {
        return None;
    }
    let evidence = data.get("evidence").and_then(Value::as_array);
    let evidence = evidence.into_iter().flatten().filter_map(Value::as_str);
    Some(DoneReport {
        summary: data.get("summary")?.as_str()?.to_owned(),
        evidence: evidence.map(str::to_owned).collect(),
    })
}
