//! The assignment and its criteria as the models read them.

use fl_base::utf16;
use fl_proto::worker_assignment::{
    AcceptanceCriterion, LedgerCriterion, WorkerAcceptance, WorkerAssignment,
};

const LEDGER_LIMIT: usize = 8000;
const LEDGER_CUT: usize = 7800;

fn definition<'a>(
    assignment: &'a WorkerAssignment,
    criterion: &LedgerCriterion,
) -> Option<&'a AcceptanceCriterion> {
    let criteria = &assignment.acceptance_criteria;
    criteria.iter().find(|known| known.id == criterion.id)
}

/// What backs a criterion, or why nothing does.
fn proof(criterion: &LedgerCriterion) -> String {
    match &criterion.evidence {
        Some(evidence) => format!(
            "Evidence ({}): {}",
            evidence.kind.as_str(),
            evidence.statement
        ),
        None => criterion
            .reason
            .clone()
            .unwrap_or_else(|| "Evidence pending.".to_owned()),
    }
}

/// The state of every criterion; `recent` names calls that could still prove one.
pub(super) fn ledger(state: &WorkerAcceptance, recent: &[String]) -> String {
    let lines: Vec<String> = state
        .criteria
        .iter()
        .map(|criterion| {
            let known = definition(&state.assignment, criterion);
            let description = known.map_or("", |known| known.description.as_str());
            let status = criterion.status.as_str();
            format!(
                "- {}: {status}. {description}\n  {}",
                criterion.id,
                proof(criterion)
            )
        })
        .collect();
    let mut text = lines.join("\n");
    if !recent.is_empty() {
        text.push_str("\n\nAvailable successful tool call IDs for tool_result criteria: ");
        text.push_str(&recent.join(", "));
    }
    if utf16::len(&text) <= LEDGER_LIMIT {
        return text;
    }
    let shown = utf16::head(&text, LEDGER_CUT);
    format!("{shown}\nFurther criteria remain available through Worker status or criterion list.")
}

/// The first message of the Worker for a structured assignment.
pub(super) fn prompt(assignment: &WorkerAssignment) -> String {
    let mut parts = vec!["# Objective".to_owned(), assignment.objective.clone()];
    let mut list = |title: &str, lines: &[String]| {
        parts.push(title.to_owned());
        parts.extend(lines.iter().map(|line| format!("- {line}")));
    };
    list("# User constraints", &assignment.user_constraints);
    list("# Expected outputs", &assignment.expected_outputs);
    let step = assignment.current_step.as_ref().map(std::slice::from_ref);
    let sections = [
        ("# Current step", step),
        ("# Questions to answer", assignment.questions.as_deref()),
        ("# Source scope", assignment.source_scope.as_deref()),
        ("# Sufficient result", assignment.sufficiency.as_deref()),
    ];
    for (title, lines) in sections {
        let lines = lines.unwrap_or_default();
        if !lines.is_empty() {
            parts.push(title.to_owned());
            parts.extend_from_slice(lines);
        }
    }
    parts.push("# Acceptance criteria".to_owned());
    parts.extend(assignment.acceptance_criteria.iter().map(|criterion| {
        format!(
            "- {}: {}\n  Required evidence: {}",
            criterion.id,
            criterion.description,
            criterion.evidence_requirement.as_str()
        )
    }));
    parts.push("Satisfy every acceptance criterion with actual tool execution or verification before completion; use the criterion tool if you need to report explicit evidence or a blocker.".to_owned());
    parts.join("\n\n")
}

/// What the `criterion` tool answers: the criteria, and with `whole` the assignment before them.
pub(crate) fn criterion_reply(state: Option<&WorkerAcceptance>, whole: bool) -> String {
    let Some(state) = state else {
        return "No active assignment.".to_owned();
    };
    let assignment = &state.assignment;
    let lines: Vec<String> = state
        .criteria
        .iter()
        .map(|criterion| {
            let known = definition(assignment, criterion);
            let description = known.map_or("", |known| known.description.as_str());
            let required = known.map_or("", |known| known.evidence_requirement.as_str());
            let status = criterion.status.as_str();
            format!(
                "- {}: {status}. {description}\n  Required evidence: {required}\n  {}",
                criterion.id,
                proof(criterion)
            )
        })
        .collect();
    let ledger = lines.join("\n");
    if !whole {
        return ledger;
    }
    let mut parts = vec![
        format!("# Objective\n{}", assignment.objective),
        format!(
            "# User constraints (verbatim)\n{}",
            assignment.user_constraints.join("\n")
        ),
        format!(
            "# Expected outputs\n{}",
            assignment.expected_outputs.join("\n")
        ),
    ];
    if let Some(step) = assignment
        .current_step
        .as_deref()
        .filter(|step| !step.is_empty())
    {
        parts.push(format!("# Current step\n{step}"));
    }
    let sections = [
        ("# Questions to answer", &assignment.questions),
        ("# Source scope", &assignment.source_scope),
        ("# Sufficient result", &assignment.sufficiency),
    ];
    for (title, lines) in sections {
        if let Some(lines) = lines.as_deref().filter(|lines| !lines.is_empty()) {
            parts.push(format!("{title}\n{}", lines.join("\n")));
        }
    }
    parts.push(format!("# Acceptance criteria\n{ledger}"));
    parts.join("\n\n")
}
