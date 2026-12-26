//! Runs one review from scope to summary.

pub(crate) mod checks;
mod coverage;
pub(crate) mod merge;
mod reviewers;
mod verifiers;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{Abort, Error, Result};
use fl_events::subagent::SubagentUsage;
use fl_proto_services::review::ReviewMode;
use fl_proto_services::review_findings::score_findings;
use fl_proto_services::review_run::{
    ReviewFinding, ReviewJob, ReviewJobRole, ReviewJobStatus, ReviewNote, ReviewNoteCode,
    ReviewRun, ReviewRunStatus, ReviewScopeKind, ReviewStage,
};

use crate::agents::plan::{model_key, plan_reviewers};
use crate::agents::reports::JudgeOutput;
use crate::agents::system::judge_system;
use crate::agents::user::judge_prompt;
use crate::agents::{AgentRequest, AgentResult, Report, find_brief_paths, run_agent};
use crate::scope::{ReviewScope, resolve_review_scope};
use crate::service::ReviewDeps;
use crate::sessions::SessionFactsReader;
use crate::storage::{Dismissal, Storage};
use crate::text::{clip, clip_redacted, split_lines, squash};
use checks::{Candidate, CheckedFile, check_candidate};

const ERROR_LENGTH: usize = 600;
const SUMMARY_LENGTH: usize = 4000;

/// The run that stages write and commands read while it goes on.
pub(crate) type SharedRun = Arc<Mutex<ReviewRun>>;

pub(crate) fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn add_usage(run: &mut ReviewRun, usage: &SubagentUsage) {
    run.usage.input += usage.input;
    run.usage.output += usage.output;
    if let Some(cost) = usage.cost {
        run.usage.cost = Some(run.usage.cost.unwrap_or(0.0) + cost);
    }
}

pub(crate) fn note(run: &mut ReviewRun, code: ReviewNoteCode, detail: Option<String>) {
    run.notes.push(ReviewNote { code, detail });
}

/// Ends the jobs a finished or cut off run leaves behind.
pub(crate) fn stop_open_jobs(run: &mut ReviewRun) {
    for job in &mut run.jobs {
        if matches!(
            job.status,
            ReviewJobStatus::Queued | ReviewJobStatus::Running
        ) {
            job.status = ReviewJobStatus::Stopped;
        }
    }
}

/// What the stages of one run share.
struct RunContext<'a> {
    deps: &'a ReviewDeps,
    storage: &'a Storage,
    run: &'a SharedRun,
    scope: &'a ReviewScope,
    signal: &'a Abort,
}

impl RunContext<'_> {
    fn run(&self) -> MutexGuard<'_, ReviewRun> {
        lock(self.run)
    }

    /// A failed save is not a failed review: the next one writes the same state.
    async fn save(&self) {
        let _ = self.storage.save(self.run).await;
    }
}

fn decision_key(file: &str, title: &str) -> String {
    format!("{file}|{}", squash(title).to_lowercase())
}

fn inside_project(path: &str) -> bool {
    !path.is_empty() && !Path::new(path).is_absolute() && !path.split('/').any(|part| part == "..")
}

/// Checks what reviewers raised. Findings the user marked as intended are dropped, and every text
/// is redacted before it is stored.
async fn check_candidates(
    ctx: &RunContext<'_>,
    candidates: &[Candidate],
    decisions: &[Dismissal],
) -> Vec<ReviewFinding> {
    let scope = ctx.scope;
    let decided: HashSet<String> = decisions
        .iter()
        .map(|item| decision_key(&item.file, &item.title))
        .collect();
    let mut texts: HashMap<&str, Option<Vec<String>>> = HashMap::new();
    let mut findings: Vec<ReviewFinding> = Vec::new();
    let mut dropped = 0;
    for candidate in candidates {
        let path = candidate.file.as_str();
        if !inside_project(path) || decided.contains(&decision_key(path, &candidate.title)) {
            dropped += 1;
            continue;
        }
        if !texts.contains_key(path) {
            let bytes = tokio::fs::read(ctx.deps.cwd.join(path)).await.ok();
            let lines = bytes.map(|bytes| split_lines(&fl_base::strings::lossy(bytes)));
            texts.insert(path, lines);
        }
        let in_scope = scope.files.iter().find(|file| file.path == path);
        let change = scope.kind == ReviewScopeKind::Change;
        let file = CheckedFile {
            lines: texts.get(path).and_then(|lines| lines.as_deref()),
            changed: in_scope
                .filter(|_| change)
                .and_then(|file| file.changed.as_deref()),
            outside_change: change && in_scope.is_none(),
        };
        match check_candidate(format!("f{}", findings.len() + 1), candidate, &file) {
            Ok(mut finding) => {
                let clean = |text: &mut String| {
                    *text = fl_base::redact::redact(text).into_owned();
                };
                clean(&mut finding.title);
                clean(&mut finding.body);
                clean(&mut finding.evidence);
                if let Some(suggestion) = &mut finding.suggestion {
                    clean(suggestion);
                }
                findings.push(finding);
            }
            Err(_) => dropped += 1,
        }
    }
    if dropped > 0 {
        note(
            &mut ctx.run(),
            ReviewNoteCode::Dropped,
            Some(dropped.to_string()),
        );
    }
    findings
}

/// The closing summary of a swarm. The judge words what code already computed.
async fn run_judge(ctx: &RunContext<'_>) {
    let (model, system, prompt) = {
        let mut run = ctx.run();
        let Some(model) = run.models.first().cloned() else {
            return;
        };
        run.stage = ReviewStage::Summary;
        run.jobs.push(ReviewJob {
            id: "j1".to_owned(),
            role: ReviewJobRole::Judge,
            lens: String::new(),
            model: model_key(&model),
            shard: None,
            status: ReviewJobStatus::Running,
            findings: None,
            error: None,
        });
        (
            model,
            judge_system(run.language.as_deref()),
            judge_prompt(&run),
        )
    };
    ctx.save().await;
    let request = AgentRequest {
        report: Report::Judge,
        id: "j1",
        model: &model,
        system,
        prompt,
        signal: ctx.signal.clone(),
    };
    let report: AgentResult<JudgeOutput> = run_agent(ctx.deps, request).await;
    let mut run = ctx.run();
    add_usage(&mut run, &report.usage);
    let (status, error) = match report.data {
        Ok(data) => {
            let summary = clip(fl_base::strings::trim(&data.summary), SUMMARY_LENGTH);
            run.summary = Some(fl_base::redact::redact(&summary).into_owned());
            (ReviewJobStatus::Done, None)
        }
        Err(_) if ctx.signal.is_aborted() => return,
        Err(error) => {
            let error = clip_redacted(&error, ERROR_LENGTH);
            note(&mut run, ReviewNoteCode::JudgeFailed, Some(error.clone()));
            (ReviewJobStatus::Failed, Some(error))
        }
    };
    if let Some(job) = run.jobs.iter_mut().find(|job| job.id == "j1") {
        job.status = status;
        job.error = error;
    }
}

async fn review(ctx: &RunContext<'_>) {
    let plans = {
        let mut run = ctx.run();
        let plans = plan_reviewers(run.mode, &run.lenses, &run.models, &ctx.scope.files);
        run.jobs = plans.iter().map(reviewers::reviewer_job).collect();
        run.stage = ReviewStage::Review;
        plans
    };
    ctx.save().await;
    let decisions = ctx.storage.dismissals().await;
    let known: Vec<String> = decisions
        .iter()
        .map(|item| format!("{}: {}", item.file, item.title))
        .collect();
    let stage = reviewers::run_reviewers(ctx, &plans, &known).await;
    // Reviewers of different lenses and models raise the same defect: verify it once.
    let candidates =
        merge::merge_findings(&check_candidates(ctx, &stage.candidates, &decisions).await);
    let verify = {
        let mut run = ctx.run();
        let verify =
            run.mode != ReviewMode::Single && !candidates.is_empty() && !ctx.signal.is_aborted();
        run.findings = candidates;
        if verify {
            run.stage = ReviewStage::Verify;
        }
        verify
    };
    if verify {
        ctx.save().await;
        verifiers::run_verifiers(ctx).await;
    }
    let swarm = {
        let mut run = ctx.run();
        run.findings = merge::merge_findings(&run.findings);
        let unread = coverage::finish_coverage(&mut run, ctx.scope, &stage);
        let (score, verdict) = score_findings(&run.findings, run.mode);
        run.score = Some(f64::from(score));
        run.verdict = Some(verdict);
        run.incomplete = stage.failed > 0 || unread > 0 || ctx.signal.is_aborted();
        run.mode == ReviewMode::Swarm
    };
    if swarm && !ctx.signal.is_aborted() {
        run_judge(ctx).await;
    }
}

async fn resolve_and_review(
    deps: &ReviewDeps,
    storage: &Storage,
    reader: &SessionFactsReader,
    run: &SharedRun,
    signal: &Abort,
) -> Result<()> {
    let target = lock(run).target.clone();
    let find = Box::new(move |text: String| {
        Box::pin(async move { find_brief_paths(deps, run, &text, signal).await })
            as fl_base::BoxFuture<'_, _>
    });
    let scope = resolve_review_scope(&deps.cwd, &target, reader, signal, find).await?;
    coverage::describe_scope(&mut lock(run), &scope);
    if scope.files.is_empty() && scope.deleted.is_empty() {
        return Err(Error::invalid("There is nothing to review in this target."));
    }
    review(&RunContext {
        deps,
        storage,
        run,
        scope: &scope,
        signal,
    })
    .await;
    Ok(())
}

/// Never fails: an error ends the run as failed, a stop ends it as stopped with everything
/// verified so far kept.
pub(crate) async fn execute_review_run(
    deps: &ReviewDeps,
    storage: &Storage,
    reader: &SessionFactsReader,
    run: &SharedRun,
    signal: &Abort,
) {
    let ended = resolve_and_review(deps, storage, reader, run, signal).await;
    {
        let mut run = lock(run);
        let stopped = signal.is_aborted();
        match ended {
            Ok(()) => {
                run.status = if stopped {
                    ReviewRunStatus::Stopped
                } else {
                    ReviewRunStatus::Done
                };
            }
            Err(error) => {
                run.status = if stopped {
                    ReviewRunStatus::Stopped
                } else {
                    ReviewRunStatus::Failed
                };
                run.incomplete = true;
                if !stopped {
                    run.error = Some(clip_redacted(&error.message, ERROR_LENGTH));
                }
            }
        }
        if stopped {
            note(&mut run, ReviewNoteCode::Interrupted, None);
        }
        stop_open_jobs(&mut run);
        run.stage = ReviewStage::Done;
        run.finished_at = Some(fl_base::time::now_iso());
    }
    let _ = storage.save(run).await;
}
