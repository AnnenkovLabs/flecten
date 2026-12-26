//! Runs the reviewers of a plan and collects what they raised and what they covered.

use std::collections::{HashMap, HashSet};

use fl_base::strings::trim;
use fl_proto_services::review::ReviewLens;
use fl_proto_services::review_run::{ReviewJob, ReviewJobRole, ReviewJobStatus, ReviewNoteCode};
use futures_util::StreamExt;

use super::checks::{Candidate, normalize_path};
use super::{RunContext, add_usage, note};
use crate::agents::plan::{ReviewerPlan, model_key};
use crate::agents::reports::{ReportedFinding, ReviewerOutput, to_severity};
use crate::agents::system::{ReviewerBrief, reviewer_system};
use crate::agents::user::reviewer_prompt;
use crate::agents::{AgentRequest, AgentResult, Report, concurrency, run_agent};
use crate::text::{clip, clip_redacted};

const MAX_REVIEWER_NOTES: usize = 12;
const ERROR_LENGTH: usize = 400;
const NOTE_LENGTH: usize = 600;
const REASON_LENGTH: usize = 200;

#[derive(Default)]
pub(super) struct ReviewersResult {
    pub candidates: Vec<Candidate>,
    /// Files at least one reviewer read.
    pub reviewed: HashSet<String>,
    /// Files reviewers said they left unread, with the reason.
    pub declared: HashMap<String, String>,
    pub failed: usize,
    notes: usize,
}

/// The lens a job or a finding is filed under: a built-in id or a custom title.
fn lens_key(lens: Option<&ReviewLens>) -> String {
    match lens {
        Some(ReviewLens::Builtin { id }) => id.as_str().to_owned(),
        Some(ReviewLens::Custom { title, .. }) => title.clone(),
        None => String::new(),
    }
}

pub(super) fn reviewer_job(plan: &ReviewerPlan) -> ReviewJob {
    ReviewJob {
        id: plan.id.clone(),
        role: ReviewJobRole::Reviewer,
        lens: if plan.alone {
            String::new()
        } else {
            lens_key(plan.lenses.first())
        },
        model: model_key(&plan.model),
        shard: (plan.shards > 1).then_some(plan.shard as u64),
        status: ReviewJobStatus::Queued,
        findings: None,
        error: None,
    }
}

fn candidate(item: ReportedFinding, plan: &ReviewerPlan, job_lens: &str) -> Candidate {
    let lens = item
        .lens
        .as_deref()
        .map(trim)
        .filter(|lens| !lens.is_empty());
    Candidate {
        title: item.title,
        severity: to_severity(&item.severity),
        confidence: item.confidence,
        file: normalize_path(&item.file),
        start_line: item.start_line,
        end_line: item.end_line,
        evidence: item.evidence,
        body: item.body,
        suggestion: item.suggestion,
        pre_existing: item.pre_existing == Some(true),
        lens: lens.unwrap_or(job_lens).to_owned(),
        reviewer: plan.id.clone(),
        model: model_key(&plan.model),
    }
}

async fn run_one(
    ctx: &RunContext<'_>,
    plan: &ReviewerPlan,
    decisions: &[String],
    result: &std::sync::Mutex<ReviewersResult>,
) {
    let (lens, system) = {
        let mut run = ctx.run();
        let brief = ReviewerBrief {
            rules: &ctx.scope.rules,
            decisions,
            note: run.note.as_deref(),
            language: run.language.as_deref(),
        };
        let system = reviewer_system(plan, &brief);
        let Some(job) = run.jobs.iter_mut().find(|job| job.id == plan.id) else {
            return;
        };
        if ctx.signal.is_aborted() {
            return;
        }
        job.status = ReviewJobStatus::Running;
        (job.lens.clone(), system)
    };
    ctx.save().await;
    let request = AgentRequest {
        report: Report::Reviewer,
        id: &plan.id,
        model: &plan.model,
        system,
        prompt: reviewer_prompt(ctx.scope, plan),
        signal: ctx.signal.clone(),
    };
    let report: AgentResult<ReviewerOutput> = run_agent(ctx.deps, request).await;
    {
        let mut run = ctx.run();
        add_usage(&mut run, &report.usage);
        if ctx.signal.is_aborted() {
            return;
        }
        let mut result = super::lock(result);
        match report.data {
            Err(error) => {
                let error = clip_redacted(&error, ERROR_LENGTH);
                result.failed += 1;
                note(
                    &mut run,
                    ReviewNoteCode::ReviewerFailed,
                    Some(format!("{}: {error}", plan.id)),
                );
                if let Some(job) = run.jobs.iter_mut().find(|job| job.id == plan.id) {
                    job.status = ReviewJobStatus::Failed;
                    job.error = Some(error);
                }
            }
            Ok(data) => {
                let raised = data.findings.len() as u64;
                result.candidates.extend(
                    data.findings
                        .into_iter()
                        .map(|item| candidate(item, plan, &lens)),
                );
                result
                    .reviewed
                    .extend(data.reviewed.iter().map(|path| normalize_path(path)));
                for item in data.skipped {
                    let reason = trim(item.reason.as_deref().unwrap_or_default());
                    let reason = fl_base::redact::redact(&clip(reason, REASON_LENGTH)).into_owned();
                    result.declared.insert(normalize_path(&item.file), reason);
                }
                let text = trim(data.notes.as_deref().unwrap_or_default());
                if !text.is_empty() && result.notes < MAX_REVIEWER_NOTES {
                    result.notes += 1;
                    let detail = clip_redacted(&format!("{}: {text}", plan.id), NOTE_LENGTH);
                    note(&mut run, ReviewNoteCode::ReviewerNote, Some(detail));
                }
                if let Some(job) = run.jobs.iter_mut().find(|job| job.id == plan.id) {
                    job.findings = Some(raised);
                    job.status = ReviewJobStatus::Done;
                }
            }
        }
    }
    ctx.save().await;
}

pub(super) async fn run_reviewers(
    ctx: &RunContext<'_>,
    plans: &[ReviewerPlan],
    decisions: &[String],
) -> ReviewersResult {
    let result = std::sync::Mutex::default();
    futures_util::stream::iter(plans)
        .for_each_concurrent(concurrency(ctx.deps), |plan| {
            run_one(ctx, plan, decisions, &result)
        })
        .await;
    result
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
