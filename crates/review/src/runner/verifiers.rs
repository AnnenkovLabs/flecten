//! Sends candidates to verifiers and writes their decisions into the findings of the run.

use std::collections::HashSet;

use fl_base::strings::trim;
use fl_proto_services::review_run::{
    ReviewFinding, ReviewJob, ReviewJobRole, ReviewJobStatus, ReviewNoteCode, ReviewVerification,
};
use futures_util::StreamExt;

use super::checks::normalize_path;
use super::{RunContext, add_usage, note};
use crate::agents::plan::{VerifierPlan, model_key, plan_verifiers};
use crate::agents::reports::{Decision, VerifierOutput, to_severity};
use crate::agents::system::verifier_system;
use crate::agents::user::verifier_prompt;
use crate::agents::{AgentRequest, AgentResult, Report, concurrency, run_agent};
use crate::text::{clip, clip_redacted};

const ERROR_LENGTH: usize = 400;
const REASON_LENGTH: usize = 600;
const EVIDENCE_LENGTH: usize = 600;

fn apply_decision(findings: &mut [ReviewFinding], at: usize, decision: &Decision) {
    let survivor = decision
        .duplicate_of
        .as_deref()
        .map(trim)
        .and_then(|id| findings.iter().position(|finding| finding.id == id));
    let survivor = survivor
        .filter(|&other| other != at)
        .map(|other| findings[other].id.clone());
    let target = &mut findings[at];
    let reason = clip_redacted(trim(&decision.reason), REASON_LENGTH);
    // A refutation has to quote the code that contradicts the claim.
    let quoted = decision
        .evidence
        .as_ref()
        .is_some_and(|evidence| !trim(&evidence.quote).is_empty());
    if !reason.is_empty() {
        target.verification_reason = Some(reason);
    }
    target.verification = match trim(&decision.decision).to_lowercase().as_str() {
        "duplicate" => match survivor {
            Some(id) => {
                target.duplicate_of = Some(id);
                ReviewVerification::Duplicate
            }
            None => ReviewVerification::Unresolved,
        },
        "refuted" if quoted => ReviewVerification::Refuted,
        "confirmed" => ReviewVerification::Confirmed,
        _ => ReviewVerification::Unresolved,
    };
    if target.verification != ReviewVerification::Confirmed {
        return;
    }
    if let Some(severity) = decision.severity.as_deref().filter(|s| !s.is_empty()) {
        target.severity = to_severity(severity);
    }
    // A corrected location is taken only inside the same file: it cannot be checked elsewhere.
    let Some(evidence) = &decision.evidence else {
        return;
    };
    if normalize_path(&evidence.file) != target.file {
        return;
    }
    let start = evidence.start_line.trunc().max(1.0) as u64;
    target.start_line = start;
    let end = evidence
        .end_line
        .unwrap_or(evidence.start_line)
        .trunc()
        .max(0.0) as u64;
    target.end_line = end.max(start);
    let quote = trim(&evidence.quote);
    if !quote.is_empty() {
        target.evidence = fl_base::redact::redact(&clip(quote, EVIDENCE_LENGTH)).into_owned();
    }
}

async fn run_one(ctx: &RunContext<'_>, plan: &VerifierPlan, system: &str) {
    let set_job = |status, error: Option<String>| {
        let mut run = ctx.run();
        if let Some(job) = run.jobs.iter_mut().find(|job| job.id == plan.id) {
            job.status = status;
            job.error = error;
        }
    };
    if ctx.signal.is_aborted() {
        return;
    }
    set_job(ReviewJobStatus::Running, None);
    ctx.save().await;
    let request = AgentRequest {
        report: Report::Verifier,
        id: &plan.id,
        model: &plan.model,
        system: system.to_owned(),
        prompt: verifier_prompt(ctx.scope, &plan.findings),
        signal: ctx.signal.clone(),
        on_event: None,
    };
    let report: AgentResult<VerifierOutput> = run_agent(ctx.deps, request).await;
    add_usage(&mut ctx.run(), &report.usage);
    if ctx.signal.is_aborted() {
        return;
    }
    match report.data {
        Err(error) => {
            let error = clip_redacted(&error, ERROR_LENGTH);
            let detail = format!("{}: {error}", plan.id);
            set_job(ReviewJobStatus::Failed, Some(error));
            note(&mut ctx.run(), ReviewNoteCode::VerifierFailed, Some(detail));
        }
        Ok(data) => {
            {
                let batch: HashSet<&str> = plan
                    .findings
                    .iter()
                    .map(|finding| finding.id.as_str())
                    .collect();
                let mut run = ctx.run();
                for decision in &data.decisions {
                    let id = trim(&decision.id);
                    let at = run.findings.iter().position(|finding| finding.id == id);
                    if let Some(at) = at.filter(|_| batch.contains(id)) {
                        apply_decision(&mut run.findings, at, decision);
                    }
                }
            }
            set_job(ReviewJobStatus::Done, None);
        }
    }
    ctx.save().await;
}

/// A candidate no verifier judged stays unverified and is shown as an open question.
pub(super) async fn run_verifiers(ctx: &RunContext<'_>) {
    let (plans, system) = {
        let mut run = ctx.run();
        let (plans, left) = plan_verifiers(&run.findings, &run.models);
        if !left.is_empty() {
            note(
                &mut run,
                ReviewNoteCode::VerifyCapped,
                Some(left.len().to_string()),
            );
        }
        run.jobs.extend(plans.iter().map(|plan| ReviewJob {
            id: plan.id.clone(),
            role: ReviewJobRole::Verifier,
            lens: String::new(),
            model: model_key(&plan.model),
            shard: None,
            status: ReviewJobStatus::Queued,
            findings: None,
            error: None,
        }));
        (
            plans,
            verifier_system(&ctx.scope.rules, run.language.as_deref()),
        )
    };
    ctx.save().await;
    futures_util::stream::iter(&plans)
        .for_each_concurrent(concurrency(ctx.deps), |plan| run_one(ctx, plan, &system))
        .await;
}
