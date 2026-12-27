//! Asks a model whether findings of different reviewers at one place are one defect. Code compares
//! words, and two reviewers seldom choose the same ones.

use super::merge::{absorb, doubtful_pairs};
use super::{RunContext, add_usage};
use crate::agents::reports::SameOutput;
use crate::agents::user::same_prompt;
use crate::agents::{AgentRequest, AgentResult, Report, run_agent};

/// More pairs than this are left as they are.
const MAX_PAIRS: usize = 40;

pub(super) async fn fold_same_defects(ctx: &RunContext<'_>) {
    let (model, prompt, asked) = {
        let run = ctx.run();
        let mut pairs = doubtful_pairs(&run.findings);
        pairs.truncate(MAX_PAIRS);
        let Some(model) = run.models.first().cloned() else {
            return;
        };
        if pairs.is_empty() || ctx.signal.is_aborted() {
            return;
        }
        let ids = |(first, second): &(usize, usize)| {
            let id = |at: usize| run.findings[at].id.clone();
            (id(*first), id(*second))
        };
        let asked: Vec<(String, String)> = pairs.iter().map(ids).collect();
        (model, same_prompt(&run.findings, &pairs), asked)
    };
    let request = AgentRequest {
        report: Report::Same,
        id: "s1",
        model: &model,
        system: fl_base::prompt!("review/same.md", trim).into_owned(),
        prompt,
        signal: ctx.signal.clone(),
        on_event: None,
    };
    let report: AgentResult<SameOutput> = run_agent(ctx.deps, request).await;
    let mut run = ctx.run();
    add_usage(&mut run, &report.usage);
    // Without an answer the findings stay apart, as they were.
    let Ok(answer) = report.data else {
        return;
    };
    for (first, second) in asked {
        let is_same = answer.same.iter().any(|pair| {
            (pair.first == first && pair.second == second)
                || (pair.first == second && pair.second == first)
        });
        let place = |id: &str| run.findings.iter().position(|finding| finding.id == id);
        let (Some(survivor), Some(other), true) = (place(&first), place(&second), is_same) else {
            continue;
        };
        let other = run.findings.remove(other);
        // The stronger one comes first, so its place does not move.
        absorb(&mut run.findings[survivor], &other);
    }
}
