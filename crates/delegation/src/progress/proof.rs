//! What is proven about a result.

use std::collections::HashSet;

use fl_proto::task_progress::{TaskCheck, TaskProgress};

const MAX_FILES: usize = 2_000;

/// A gate a result has to pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskGate {
    Criteria,
    Review,
}

/// A revision loses old approvals. A task that never needed a check can finish without a shell.
#[derive(Debug)]
pub(super) struct ProofLedger {
    files: HashSet<String>,
    pub check: TaskCheck,
    pub reviewed: bool,
    pub criteria: Option<bool>,
}

impl ProofLedger {
    pub fn new(prior: Option<&TaskProgress>) -> Self {
        let checked = prior.is_some_and(|prior| prior.check != TaskCheck::Absent);
        Self {
            files: HashSet::new(),
            check: if checked {
                TaskCheck::Required
            } else {
                TaskCheck::Absent
            },
            reviewed: false,
            criteria: None,
        }
    }

    pub fn files(&self) -> u64 {
        self.files.len() as u64
    }

    pub fn edit(&mut self, paths: Vec<String>) {
        self.check = TaskCheck::Required;
        for path in paths {
            if self.files.len() < MAX_FILES {
                self.files.insert(path);
            }
        }
    }

    /// Gates passed, and gates there are.
    pub fn gates(&self) -> (u64, u64) {
        let passed = [
            self.reviewed,
            self.check == TaskCheck::Passed,
            self.criteria == Some(true),
        ];
        let there = [
            true,
            self.check != TaskCheck::Absent,
            self.criteria.is_some(),
        ];
        let count = |gates: [bool; 3]| gates.into_iter().filter(|gate| *gate).count() as u64;
        (count(passed), count(there))
    }

    pub fn reopen(&mut self) {
        self.reviewed = false;
        self.criteria = self.criteria.map(|_| false);
        if self.check != TaskCheck::Absent {
            self.check = TaskCheck::Required;
        }
    }
}
