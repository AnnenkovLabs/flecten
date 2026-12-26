//! The goal of a run, what proves it and whether to go on.

use std::collections::HashSet;
use std::sync::Arc;

use fl_base::strings::trim;
use fl_base::{Error, Result};
use fl_events::todo::{TodoItem, TodoStatus};
use fl_ports::GoalBudget;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GoalStatus {
    Active,
    Met,
    Blocked,
    Paused,
}

/// Proof of work, for one criterion or the goal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalEvidence {
    pub detail: String,
    pub criterion: Option<usize>,
}

impl From<&str> for GoalEvidence {
    fn from(detail: &str) -> Self {
        Self {
            detail: detail.to_owned(),
            criterion: None,
        }
    }
}

/// The goal as the UI and the model see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalSnapshot {
    pub objective: String,
    pub status: GoalStatus,
    pub remaining_criteria: Vec<String>,
    pub evidence_count: usize,
}

/// What a new goal is made of.
#[derive(Clone)]
pub struct GoalInit {
    pub id: String,
    pub objective: String,
    pub criteria: Vec<String>,
    pub budget: GoalBudget,
    pub started_at: Option<i64>,
    /// Epoch milliseconds.
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl GoalInit {
    /// A goal that starts now, without criteria or limits.
    pub fn new(id: impl Into<String>, objective: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            objective: objective.into(),
            criteria: Vec::new(),
            budget: GoalBudget::default(),
            started_at: None,
            now: Arc::new(fl_base::time::now_ms),
        }
    }
}

/// The goal of one run.
#[derive(Clone)]
pub struct GoalState {
    pub id: String,
    pub objective: String,
    pub criteria: Vec<String>,
    pub status: GoalStatus,
    pub attempts: u32,
    pub started_at: i64,
    pub budget: GoalBudget,
    pub evidence: Vec<String>,
    pub blocked_reason: Option<String>,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
    met: HashSet<usize>,
    had_criteria: bool,
}

fn check_criteria(criteria: &[String]) -> Result<()> {
    match criteria
        .iter()
        .position(|criterion| trim(criterion).is_empty())
    {
        Some(index) => Err(Error::invalid(format!(
            "goal criterion {} is empty",
            index + 1
        ))),
        None => Ok(()),
    }
}

impl GoalState {
    pub fn new(init: GoalInit) -> Result<Self> {
        if trim(&init.id).is_empty() {
            return Err(Error::invalid("goal id is required"));
        }
        if trim(&init.objective).is_empty() {
            return Err(Error::invalid("goal objective is required"));
        }
        let started_at = init.started_at.unwrap_or_else(|| (init.now)());
        let mut state = Self {
            id: init.id,
            objective: init.objective,
            criteria: Vec::new(),
            status: GoalStatus::Active,
            attempts: 0,
            started_at,
            budget: init.budget,
            evidence: Vec::new(),
            blocked_reason: None,
            now: init.now,
            met: HashSet::new(),
            had_criteria: false,
        };
        state.add_criteria(&init.criteria)?;
        Ok(state)
    }

    pub fn start(&mut self) {
        self.status = GoalStatus::Active;
        self.blocked_reason = None;
        if self.started_at == 0 {
            self.started_at = (self.now)();
        }
        self.attempts += 1;
    }

    /// Marks every criterion met; the evidence, if any, must not be blank.
    pub fn mark_met(&mut self, evidence: Option<GoalEvidence>) -> Result<()> {
        self.status = GoalStatus::Met;
        self.blocked_reason = None;
        self.met.extend(0..self.criteria.len());
        match evidence {
            Some(evidence) => self.add_evidence(evidence),
            None => Ok(()),
        }
    }

    pub fn mark_blocked(&mut self, reason: Option<String>) {
        self.status = GoalStatus::Blocked;
        self.blocked_reason = reason;
    }

    /// A finished claim was sent back: only work that is still open counts, proof starts anew.
    pub fn reopen(&mut self) {
        let remaining = self.remaining_criteria();
        self.status = GoalStatus::Active;
        self.blocked_reason = None;
        self.had_criteria = !remaining.is_empty();
        self.set_criteria(remaining);
    }

    pub fn pause(&mut self) {
        if self.status == GoalStatus::Active {
            self.status = GoalStatus::Paused;
        }
    }

    pub fn resume(&mut self) {
        if self.status == GoalStatus::Paused {
            self.status = GoalStatus::Active;
        }
    }

    pub fn add_evidence(&mut self, evidence: GoalEvidence) -> Result<()> {
        if trim(&evidence.detail).is_empty() {
            return Err(Error::invalid("goal evidence detail is required"));
        }
        if let Some(index) = evidence.criterion {
            if index >= self.criteria.len() {
                return Err(Error::invalid(format!(
                    "goal criterion index out of range: {index}"
                )));
            }
            self.met.insert(index);
        }
        self.evidence.push(evidence.detail);
        Ok(())
    }

    /// Takes a new list; a criterion that was met stays met.
    pub fn replace_criteria(&mut self, criteria: Vec<String>) -> Result<()> {
        check_criteria(&criteria)?;
        self.set_criteria(criteria);
        Ok(())
    }

    fn set_criteria(&mut self, criteria: Vec<String>) {
        let met: HashSet<String> = self
            .criteria
            .drain(..)
            .enumerate()
            .filter(|(index, _)| self.met.contains(index))
            .map(|(_, criterion)| criterion)
            .collect();
        self.had_criteria |= !criteria.is_empty();
        self.met = (0..criteria.len())
            .filter(|index| met.contains(&criteria[*index]))
            .collect();
        self.criteria = criteria;
    }

    pub fn add_criteria(&mut self, criteria: &[String]) -> Result<()> {
        check_criteria(criteria)?;
        for criterion in criteria {
            if !self.criteria.contains(criterion) {
                self.criteria.push(criterion.clone());
            }
        }
        self.had_criteria |= !self.criteria.is_empty();
        Ok(())
    }

    /// Unfinished items a checklist update left out. Only an explicit status or a clear closes them.
    pub fn omitted_todos(&self, todos: &[TodoItem]) -> Vec<String> {
        if todos.is_empty() {
            return Vec::new();
        }
        let listed: HashSet<&str> = todos.iter().map(|todo| todo.content.as_str()).collect();
        let mut remaining = self.remaining_criteria();
        remaining.retain(|criterion| !listed.contains(criterion.as_str()));
        remaining
    }

    pub fn apply_todos(&mut self, todos: &[TodoItem]) {
        let mut remaining: Vec<String> = todos
            .iter()
            .filter(|todo| matches!(todo.status, TodoStatus::Pending | TodoStatus::InProgress))
            .filter(|todo| !trim(&todo.content).is_empty())
            .map(|todo| todo.content.clone())
            .collect();
        remaining.extend(self.omitted_todos(todos));
        self.set_criteria(remaining);
        self.met.clear();
        // A cleared checklist proves nothing, so the run still needs its own completion signal.
        if todos.is_empty() {
            self.had_criteria = false;
        }
        for todo in todos {
            if todo.status == TodoStatus::Completed && !trim(&todo.content).is_empty() {
                let detail = format!("Completed todo: {}", todo.content);
                if !self.evidence.contains(&detail) {
                    self.evidence.push(detail);
                }
            }
        }
    }

    pub fn has_criteria(&self) -> bool {
        self.had_criteria
    }

    pub fn remaining_criteria(&self) -> Vec<String> {
        if self.status == GoalStatus::Met {
            return Vec::new();
        }
        self.criteria
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.met.contains(index))
            .map(|(_, criterion)| criterion.clone())
            .collect()
    }

    pub fn snapshot(&self) -> GoalSnapshot {
        GoalSnapshot {
            objective: self.objective.clone(),
            status: self.status,
            remaining_criteria: self.remaining_criteria(),
            evidence_count: self.evidence.len(),
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        if self.started_at == 0 {
            return 0;
        }
        u64::try_from((self.now)().saturating_sub(self.started_at)).unwrap_or(0)
    }

    pub fn is_budget_exhausted(&self) -> bool {
        self.budget
            .max_attempts
            .is_some_and(|max| self.attempts >= max)
            || (self.started_at != 0
                && self
                    .budget
                    .max_duration_ms
                    .is_some_and(|max| self.elapsed_ms() >= max))
    }
}
