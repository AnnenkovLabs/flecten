//! What a Worker is asked to do and how its criteria are reported.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::check::{count, ensure, join, js_trim, len, opt_len, strings, utf16_len};
use crate::{Issue, Validate, parsed, str_enum};

const TEXT: usize = 8000;

str_enum!(EvidenceKind { ToolResult = "tool_result", ModelAssertion = "model_assertion" });
str_enum!(CriterionStatus { Open = "open", Met = "met", Blocked = "blocked" });
str_enum!(WorkerPhase {
    Running = "running", Reviewing = "reviewing", Accepted = "accepted",
    Unconfirmed = "unconfirmed", Stopped = "stopped", Error = "error",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceCriterion {
    pub id: String,
    pub description: String,
    pub evidence_requirement: EvidenceKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerAssignment {
    pub objective: String,
    pub user_constraints: Vec<String>,
    /// Explicit scope of the current execution; the human's input is stored separately.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_scope: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sufficiency: Option<Vec<String>>,
    pub expected_outputs: Vec<String>,
    pub acceptance_criteria: Vec<AcceptanceCriterion>,
}

/// Evidence reported for one criterion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CriterionEvidence {
    ToolResult {
        #[serde(rename = "callId")]
        call_id: String,
        statement: String,
    },
    ModelAssertion {
        statement: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CriterionReport {
    pub criterion_id: String,
    pub status: CriterionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<CriterionEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Evidence as the ledger keeps it, with the tool output that backs it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerEvidence {
    pub kind: EvidenceKind,
    pub statement: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedgerCriterion {
    pub id: String,
    pub status: CriterionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<LedgerEvidence>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerAcceptance {
    pub task_id: String,
    #[serde(default)]
    pub revision: u64,
    pub assignment: WorkerAssignment,
    pub legacy: bool,
    pub phase: WorkerPhase,
    pub directions: Vec<String>,
    pub criteria: Vec<LedgerCriterion>,
}

fn text(value: &str, path: &str, key: &str) -> Result<(), Issue> {
    len(value, 1, TEXT, path, key)
}

fn texts(values: &[String], path: &str, key: &str) -> Result<(), Issue> {
    strings(values, 32, 1, TEXT, path, key)
}

impl Validate for WorkerAssignment {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.objective, 1, 60_000, path, "objective")?;
        texts(&self.user_constraints, path, "userConstraints")?;
        opt_len(&self.current_step, 1, TEXT, path, "currentStep")?;
        let optional = [
            (&self.questions, "questions"),
            (&self.source_scope, "sourceScope"),
            (&self.sufficiency, "sufficiency"),
        ];
        for (values, key) in optional {
            texts(values.as_deref().unwrap_or_default(), path, key)?;
        }
        texts(&self.expected_outputs, path, "expectedOutputs")?;
        count(self.expected_outputs.len(), 1, 32, path, "expectedOutputs")?;
        count(
            self.acceptance_criteria.len(),
            1,
            32,
            path,
            "acceptanceCriteria",
        )?;
        for criterion in &self.acceptance_criteria {
            len(&criterion.id, 1, 80, path, "acceptanceCriteria.id")?;
            text(
                &criterion.description,
                path,
                "acceptanceCriteria.description",
            )?;
        }
        let ids: HashSet<&str> = self
            .acceptance_criteria
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        let unique = ids.len() == self.acceptance_criteria.len();
        ensure(
            unique,
            path,
            "acceptanceCriteria",
            "Criterion IDs must be unique",
        )?;
        let characters: usize = [Some(&self.objective), self.current_step.as_ref()]
            .into_iter()
            .flatten()
            .chain(
                optional
                    .iter()
                    .flat_map(|(values, _)| values.iter().flatten()),
            )
            .chain(&self.user_constraints)
            .chain(&self.expected_outputs)
            .chain(
                self.acceptance_criteria
                    .iter()
                    .flat_map(|c| [&c.id, &c.description]),
            )
            .map(|value| utf16_len(value))
            .sum();
        ensure(
            characters <= 64_000,
            path,
            "",
            "The complete assignment must fit within 64000 characters",
        )
    }
}

impl Validate for CriterionReport {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.criterion_id, 1, 80, path, "criterionId")?;
        match &self.evidence {
            Some(CriterionEvidence::ToolResult { call_id, statement }) => {
                len(call_id, 1, 200, path, "evidence.callId")?;
                text(statement, path, "evidence.statement")?;
            }
            Some(CriterionEvidence::ModelAssertion { statement }) => {
                text(statement, path, "evidence.statement")?
            }
            None => {}
        }
        opt_len(&self.reason, 1, TEXT, path, "reason")?;
        let met = self.status != CriterionStatus::Met || self.evidence.is_some();
        ensure(met, path, "evidence", "A met criterion needs evidence.")?;
        let blocked = self.status != CriterionStatus::Blocked
            || self
                .reason
                .as_deref()
                .is_some_and(|reason| !js_trim(reason).is_empty());
        ensure(
            blocked,
            path,
            "reason",
            "Describe the blocker and next necessary action.",
        )
    }
}

impl Validate for WorkerAcceptance {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.task_id, 1, usize::MAX, path, "taskId")?;
        self.assignment.validate(&join(path, "assignment"))?;
        texts(&self.directions, path, "directions")?;
        count(self.criteria.len(), 1, 32, path, "criteria")?;
        for criterion in &self.criteria {
            len(&criterion.id, 1, 80, path, "criteria.id")?;
            opt_len(&criterion.reason, 1, TEXT, path, "criteria.reason")?;
            if let Some(evidence) = &criterion.evidence {
                text(&evidence.statement, path, "criteria.evidence.statement")?;
                opt_len(&evidence.output, 0, 2000, path, "criteria.evidence.output")?;
            }
        }
        let definitions: HashMap<&str, EvidenceKind> = self
            .assignment
            .acceptance_criteria
            .iter()
            .map(|c| (c.id.as_str(), c.evidence_requirement))
            .collect();
        let ids: HashSet<&str> = self.criteria.iter().map(|c| c.id.as_str()).collect();
        let exact = self.criteria.len() == definitions.len() && ids.len() == definitions.len();
        ensure(
            exact,
            path,
            "criteria",
            "Ledger criteria must match the assignment exactly",
        )?;
        for (index, criterion) in self.criteria.iter().enumerate() {
            let definition = definitions.get(criterion.id.as_str());
            let evidence = criterion.evidence.as_ref();
            let met = criterion.status != CriterionStatus::Met
                || evidence.is_some_and(|e| {
                    definition != Some(&EvidenceKind::ToolResult)
                        || e.kind == EvidenceKind::ToolResult
                });
            let backed = evidence
                .filter(|e| e.kind == EvidenceKind::ToolResult)
                .is_none_or(|e| {
                    e.call_id.as_deref().is_some_and(|id| !id.is_empty())
                        && e.tool.as_deref().is_some_and(|tool| !tool.is_empty())
                        && e.output.is_some()
                });
            let explained =
                criterion.status != CriterionStatus::Blocked || criterion.reason.is_some();
            let ok = definition.is_some() && met && backed && explained;
            let at = join(path, "criteria");
            ensure(
                ok,
                &at,
                &index.to_string(),
                "Criterion status needs the declared evidence or a blocker reason",
            )?;
        }
        let closed = self.phase != WorkerPhase::Accepted
            || self
                .criteria
                .iter()
                .all(|c| c.status == CriterionStatus::Met);
        ensure(
            closed,
            path,
            "phase",
            "Accepted assignments cannot have open or blocked criteria",
        )
    }
}

parsed!(WorkerAssignment, CriterionReport, WorkerAcceptance);
