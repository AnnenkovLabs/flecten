//! What the Worker was asked for and which criteria are met. The journal owns this truth: prose and
//! the last summary of the Worker cannot mark a criterion with declared evidence as met.

mod evidence;
mod text;

use fl_base::hash::uuid;
use fl_base::strings::trim;
use fl_base::{Error, Result, utf16};
use fl_events::event::SessionStarted;
use fl_events::{Event, EventKind, RunResult, RunStopReason};
use fl_proto::Validate;
use fl_proto::actor::is_human;
use fl_proto::worker_assignment::{
    AcceptanceCriterion, CriterionEvidence, CriterionReport, CriterionStatus, EvidenceKind,
    LedgerCriterion, LedgerEvidence, WorkerAcceptance, WorkerAssignment, WorkerPhase,
};

use evidence::Evidence;
pub(crate) use text::criterion_reply;

const TEXT_LIMIT: usize = 8000;
/// Characters of all texts of an assignment together.
const ASSIGNMENT_LIMIT: usize = 64_000;
const USER_SOURCES: usize = 64;
const DIRECTIONS: usize = 32;

/// The assignment of the Worker with the state of its criteria.
#[derive(Debug, Default)]
pub(crate) struct Acceptance {
    state: Option<WorkerAcceptance>,
    evidence: Evidence,
    /// What the user typed, newest last.
    user_sources: Vec<String>,
}

impl Acceptance {
    /// The state after the events of a journal. Work that was going on is unconfirmed now.
    pub fn restore(events: &[Event]) -> Self {
        let mut acceptance = Self::default();
        for event in events {
            match &event.kind {
                EventKind::SessionStarted(started) => acceptance.note_start(started),
                EventKind::SteerApplied(applied) if is_human(applied.actor) => {
                    acceptance.note_words(&applied.text);
                }
                EventKind::WorkerAcceptance { acceptance: saved } => {
                    let same = acceptance.state.as_ref().map(|state| &state.task_id);
                    if same != Some(&saved.task_id) {
                        acceptance.evidence.clear();
                    }
                    acceptance.state = Some((**saved).clone());
                }
                EventKind::WorkerEvent { event } => acceptance.note_tool(event, event),
                _ => {}
            }
        }
        if let Some(state) = &mut acceptance.state
            && matches!(state.phase, WorkerPhase::Running | WorkerPhase::Reviewing)
        {
            state.phase = WorkerPhase::Unconfirmed;
        }
        acceptance
    }

    pub fn state(&self) -> Option<&WorkerAcceptance> {
        self.state.as_ref()
    }

    /// There is an assignment and it is not done.
    pub fn is_unfinished(&self) -> bool {
        self.phase()
            .is_some_and(|phase| phase != WorkerPhase::Accepted)
    }

    pub fn phase(&self) -> Option<WorkerPhase> {
        self.state.as_ref().map(|state| state.phase)
    }

    /// Remembers the prompt of a run if a person wrote it.
    pub fn note_start(&mut self, started: &SessionStarted) {
        let set = |flag: Option<bool>| flag == Some(true);
        let own = !set(started.internal) && !set(started.resumed) && !set(started.continuation);
        if own && is_human(started.actor) {
            self.note_words(&started.prompt);
        }
    }

    pub fn note_words(&mut self, text: &str) {
        if self.user_sources.last().is_some_and(|last| last == text) {
            return;
        }
        if self.user_sources.len() == USER_SOURCES {
            self.user_sources.remove(0);
        }
        self.user_sources.push(text.to_owned());
    }

    /// Starts an assignment and gives the prompt of the Worker.
    pub fn begin(
        &mut self,
        task: Option<&str>,
        assignment: Option<WorkerAssignment>,
    ) -> Result<String> {
        let legacy = assignment.is_none();
        let task = task.unwrap_or_default();
        let assignment = assignment.unwrap_or_else(|| self.plain_assignment(task));
        let criteria = assignment
            .acceptance_criteria
            .iter()
            .map(|criterion| open(&criterion.id, None))
            .collect();
        let mut state = WorkerAcceptance {
            task_id: uuid(),
            revision: 0,
            assignment,
            legacy,
            phase: WorkerPhase::Running,
            directions: Vec::new(),
            criteria,
        };
        state
            .validate("")
            .map_err(|issue| Error::invalid(issue.to_string()))?;
        let prompt = if legacy {
            task.to_owned()
        } else {
            text::prompt(&state.assignment)
        };
        self.evidence.clear();
        self.state = Some(state);
        Ok(prompt)
    }

    /// A task in prose with the last words of the user, as far as they fit.
    fn plain_assignment(&self, task: &str) -> WorkerAssignment {
        let mut assignment = WorkerAssignment {
            objective: task.to_owned(),
            user_constraints: Vec::new(),
            current_step: None,
            questions: None,
            source_scope: None,
            sufficiency: None,
            expected_outputs: vec!["The requested result, preserving the original task.".to_owned()],
            acceptance_criteria: vec![AcceptanceCriterion {
                id: "result".to_owned(),
                description: "Deliver the requested result matching the user's intent and taste, and report what was produced and any remaining work.".to_owned(),
                evidence_requirement: EvidenceKind::ModelAssertion,
            }],
        };
        let criterion = &assignment.acceptance_criteria[0];
        let used: usize = [
            &assignment.objective,
            &assignment.expected_outputs[0],
            &criterion.id,
            &criterion.description,
        ]
        .into_iter()
        .map(|text| utf16::len(text))
        .sum();
        let room = ASSIGNMENT_LIMIT.saturating_sub(used).min(TEXT_LIMIT);
        let quote = self
            .user_sources
            .last()
            .map(|quote| utf16::head(quote, room));
        if let Some(quote) = quote.filter(|quote| !quote.is_empty()) {
            assignment.user_constraints.push(quote.to_owned());
        }
        assignment
    }

    /// Keeps the result of a tool call; `shown` is the event with the ids that the user sees.
    pub fn note_tool(&mut self, event: &Event, shown: &Event) {
        let Some(state) = &self.state else { return };
        if let (
            EventKind::ToolFinished { call, result },
            EventKind::ToolFinished { call: shown, .. },
        ) = (&event.kind, &shown.kind)
        {
            self.evidence.note(call, &shown.id, result, state.revision);
        }
    }

    /// Takes the reports of the Worker in their order; those before a refused one hold.
    pub fn report(&mut self, reports: &[CriterionReport]) -> Result<()> {
        if reports.is_empty() {
            return Err(Error::invalid("Provide at least one criterion report"));
        }
        reports
            .iter()
            .try_for_each(|report| self.report_one(report))
    }

    fn report_one(&mut self, report: &CriterionReport) -> Result<()> {
        let revision = self.state.as_ref().map_or(0, |state| state.revision);
        let Some(state) = self
            .state
            .as_mut()
            .filter(|state| state.phase == WorkerPhase::Running)
        else {
            return Err(Error::invalid("No running assignment to report against"));
        };
        let requirement = requirement(&state.assignment, &report.criterion_id);
        let criterion = state
            .criteria
            .iter_mut()
            .find(|criterion| criterion.id == report.criterion_id);
        let (Some(requirement), Some(criterion)) = (requirement, criterion) else {
            return Err(Error::invalid("Unknown criterion ID; use criterion list"));
        };
        if report.status == CriterionStatus::Met && report.evidence.is_none() {
            return Err(Error::invalid("A met criterion needs evidence"));
        }
        if report.status == CriterionStatus::Blocked && report.reason.is_none() {
            return Err(Error::invalid(
                "A blocked criterion needs its reason and next necessary action",
            ));
        }
        let evidence = match &report.evidence {
            None => None,
            Some(CriterionEvidence::ModelAssertion { statement }) => Some(assertion(statement)),
            Some(CriterionEvidence::ToolResult { call_id, statement }) => {
                let Some(found) = self.evidence.find(call_id, revision) else {
                    return Err(Error::invalid(
                        "Evidence must reference a successful tool result from this assignment",
                    ));
                };
                Some(LedgerEvidence {
                    kind: EvidenceKind::ToolResult,
                    statement: statement.clone(),
                    call_id: Some(found.shown_id.clone()),
                    tool: Some(found.tool.clone()),
                    output: Some(found.output.clone()),
                })
            }
        };
        let backed = evidence
            .as_ref()
            .is_some_and(|evidence| evidence.kind == EvidenceKind::ToolResult);
        if report.status == CriterionStatus::Met
            && requirement == EvidenceKind::ToolResult
            && !backed
        {
            return Err(Error::invalid(
                "This criterion requires an observed successful tool result, not a model assertion",
            ));
        }
        criterion.status = report.status;
        criterion.evidence = evidence;
        criterion.reason = report.reason.clone();
        Ok(())
    }

    /// Goes on with a new direction, after which every criterion is checked again.
    pub fn reopen(&mut self, direction: &str) {
        let Some(state) = &mut self.state else { return };
        state.revision += 1;
        state.phase = WorkerPhase::Running;
        if state.directions.len() == DIRECTIONS {
            state.directions.remove(0);
        }
        state
            .directions
            .push(utf16::head(direction, TEXT_LIMIT).to_owned());
        for criterion in &mut state.criteria {
            *criterion = open(&criterion.id, Some("Recheck after the latest direction."));
        }
    }

    /// Goes on with the unfinished assignment and gives the prompt of the Worker.
    pub fn resume(&mut self) -> Result<String> {
        let Some(state) = self
            .state
            .as_mut()
            .filter(|state| state.phase != WorkerPhase::Accepted)
        else {
            return Err(Error::invalid("No unfinished assignment to resume"));
        };
        state.phase = WorkerPhase::Running;
        let prompt = text::prompt(&state.assignment);
        let directions = state.directions.join("\n\n");
        Ok(format!(
            "{prompt}\n\n# Additional execution directions\n{directions}\n\n# Previous acceptance state\n{}\n\nInspect actual state before resuming. Work on the open or blocked criteria without claiming they are already met.",
            self.markdown()
        ))
    }

    /// The Worker ended. Its summary is the evidence of open criteria that need only its word.
    pub fn review(&mut self, result: &RunResult, failed: bool) {
        let Some(state) = &mut self.state else { return };
        let finished = matches!(result.stop_reason, RunStopReason::Done | RunStopReason::End);
        if !failed && finished && !trim(&result.summary).is_empty() {
            let statement = utf16::head(&result.summary, TEXT_LIMIT);
            for criterion in &mut state.criteria {
                let needed = requirement(&state.assignment, &criterion.id);
                if criterion.status == CriterionStatus::Open
                    && needed == Some(EvidenceKind::ModelAssertion)
                {
                    criterion.status = CriterionStatus::Met;
                    criterion.evidence = Some(assertion(statement));
                }
            }
        }
        state.phase = WorkerPhase::Reviewing;
    }

    pub fn enter(&mut self, phase: WorkerPhase) {
        if let Some(state) = &mut self.state {
            state.phase = phase;
        }
    }

    /// Whether something keeps a structured assignment from its end: a blocker, or a criterion
    /// whose tool result is missing.
    pub fn is_unmet(&self) -> bool {
        self.state.as_ref().is_some_and(|state| {
            state
                .criteria
                .iter()
                .any(|criterion| match criterion.status {
                    CriterionStatus::Met => false,
                    CriterionStatus::Blocked => true,
                    CriterionStatus::Open => {
                        requirement(&state.assignment, &criterion.id)
                            == Some(EvidenceKind::ToolResult)
                    }
                })
        })
    }

    pub fn has_open_criteria(&self) -> bool {
        let met = |criterion: &LedgerCriterion| criterion.status == CriterionStatus::Met;
        self.state
            .as_ref()
            .is_some_and(|state| !state.criteria.iter().all(met))
    }

    /// Why the Worker may not finish yet.
    pub fn worker_guard(&self) -> Option<String> {
        let structured = self.state.as_ref().is_some_and(|state| !state.legacy);
        (structured && self.is_unmet()).then(|| self.markdown())
    }

    /// Why the Talker may not write its final answer yet; `active` while the Worker works.
    pub fn talker_guard(&self, active: bool) -> Option<String> {
        if active {
            return Some("Worker execution or acceptance review is still running. Use a short <status>...</status> HTML block or Markdown for progress updates; final <summary>/<complete> is unavailable.".to_owned());
        }
        let phase = self
            .phase()
            .filter(|phase| *phase != WorkerPhase::Accepted)?;
        Some(format!(
            "Completion remains unconfirmed ({}). Report open or blocked criteria in a short <status>...</status> block or Markdown and preserve their evidence.\n{}",
            phase.as_str(),
            self.markdown()
        ))
    }

    /// The criteria with their evidence, for the model.
    pub fn markdown(&self) -> String {
        let Some(state) = &self.state else {
            return "No assignment.".to_owned();
        };
        let recent = if self.is_unmet() {
            self.evidence.recent(state.revision)
        } else {
            Vec::new()
        };
        text::ledger(state, &recent)
    }
}

fn open(id: &str, reason: Option<&str>) -> LedgerCriterion {
    LedgerCriterion {
        id: id.to_owned(),
        status: CriterionStatus::Open,
        reason: reason.map(str::to_owned),
        evidence: None,
    }
}

fn assertion(statement: &str) -> LedgerEvidence {
    LedgerEvidence {
        kind: EvidenceKind::ModelAssertion,
        statement: statement.to_owned(),
        call_id: None,
        tool: None,
        output: None,
    }
}

fn requirement(assignment: &WorkerAssignment, id: &str) -> Option<EvidenceKind> {
    let criteria = &assignment.acceptance_criteria;
    let found = criteria.iter().find(|criterion| criterion.id == id);
    found.map(|criterion| criterion.evidence_requirement)
}
