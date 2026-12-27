//! Runs one review from scope to summary.

pub(crate) mod checks;
mod coverage;
pub(crate) mod merge;
mod reviewers;
mod same;
mod verifiers;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{Abort, Error, Result};
use fl_events::subagent::SubagentUsage;
use fl_proto_services::review::{ReviewMode, ReviewTriage};
use fl_proto_services::review_findings::score_findings;
use fl_proto_services::review_run::{
    ReviewFinding, ReviewJob, ReviewJobRole, ReviewJobStatus, ReviewNote, ReviewNoteCode,
    ReviewRun, ReviewRunStatus, ReviewScopeKind, ReviewSkipReason, ReviewStage,
};

use crate::agents::plan::{model_key, plan_reviewers};
use crate::agents::reports::JudgeOutput;
use crate::agents::system::judge_system;
use crate::agents::user::judge_prompt;
use crate::agents::{AgentRequest, AgentResult, Report, find_brief_paths, run_agent};
use crate::scope::diff::{OldLines, old_hunks};
use crate::scope::{DiffStatus, ReviewScope, read_source, resolve_review_scope};
use crate::service::ReviewDeps;
use crate::sessions::SessionFactsReader;
use crate::storage::{Dismissal, Storage};
use crate::text::{clip, clip_redacted, split_lines, squash};
use checks::{Candidate, CheckedFile, check_candidate, quoted_once};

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
    decisions: Vec<Dismissal>,
    /// The files as they stood when the run started, so that later edits do not unmoor a quote.
    sources: Mutex<HashMap<String, Source>>,
    /// Findings are published by one stage at a time.
    publishing: tokio::sync::Mutex<()>,
}

/// The lines of one file, or nothing when it cannot be read.
type Source = Option<Arc<[String]>>;

impl RunContext<'_> {
    fn run(&self) -> MutexGuard<'_, ReviewRun> {
        lock(self.run)
    }

    /// A failed save is not a failed review: the next one writes the same state.
    async fn save(&self) {
        let _ = self.storage.save(self.run).await;
    }

    /// The whole diff of the change on disk, for the parts a prompt has no room for. The path is
    /// relative to the project when it lies inside.
    async fn save_diff(&self) -> Option<String> {
        let files = self.scope.files.iter().chain(&self.scope.deleted);
        let patches: Vec<&str> = files
            .filter_map(|file| file.patch.as_deref())
            .filter(|patch| !patch.is_empty())
            .collect();
        if patches.is_empty() {
            return None;
        }
        let id = self.run().id.clone();
        let path = self.storage.save_diff(&id, patches.join("\n")).await?;
        let shown = path.strip_prefix(&self.deps.cwd).unwrap_or(&path);
        Some(shown.to_string_lossy().into_owned())
    }

    /// A file is read once, on its first use.
    async fn source(&self, path: &str) -> Source {
        if let Some(known) = lock(&self.sources).get(path) {
            return known.clone();
        }
        let head = self.scope.head.as_deref();
        let text = read_source(&self.deps.cwd, head, path, self.signal).await;
        let lines: Source = text.map(|text| split_lines(&text).into());
        lock(&self.sources).insert(path.to_owned(), lines.clone());
        lines
    }
}

fn decision_key(file: &str, title: &str) -> String {
    format!("{file}|{}", squash(title).to_lowercase())
}

fn inside_project(path: &str) -> bool {
    !path.is_empty() && !Path::new(path).has_root() && !path.split('/').any(|part| part == "..")
}

/// Checks what reviewers raised and counts what did not pass. A finding the user marked as intended
/// is dropped, or arrives dismissed when only its words changed. Every text is redacted before it is
/// stored.
async fn check_candidates(
    ctx: &RunContext<'_>,
    candidates: &[Candidate],
) -> (Vec<ReviewFinding>, usize) {
    let scope = ctx.scope;
    let decided: HashSet<String> = ctx
        .decisions
        .iter()
        .map(|item| decision_key(&item.file, &item.title))
        .collect();
    let mut findings: Vec<ReviewFinding> = Vec::new();
    let mut dropped = 0;
    for candidate in candidates {
        let path = candidate.file.as_str();
        if !inside_project(path) || decided.contains(&decision_key(path, &candidate.title)) {
            dropped += 1;
            continue;
        }
        let in_scope = scope.files.iter().find(|file| file.path == path);
        let removed = scope.deleted.iter().find(|file| file.path == path);
        let old: Vec<OldLines> = in_scope
            .or(removed)
            .and_then(|file| file.patch.as_deref())
            .map(old_hunks)
            .unwrap_or_default();
        let gone = removed.is_some_and(|file| file.status == DiffStatus::Deleted);
        // A file the change removed is what it was before the change.
        let lines: Source = match gone {
            true => Some(old.iter().flat_map(|hunk| hunk.lines.clone()).collect()),
            false => ctx.source(path).await,
        };
        let change = scope.kind == ReviewScopeKind::Change;
        let file = CheckedFile {
            lines: lines.as_deref(),
            changed: in_scope
                .filter(|_| change)
                .and_then(|file| file.changed.as_deref()),
            outside_change: change && in_scope.is_none() && !gone,
            old: &old,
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
                let same_code =
                    |item: &Dismissal| item.file == finding.file && item.quotes(&finding.evidence);
                if ctx.decisions.iter().any(same_code)
                    && lines
                        .as_deref()
                        .is_some_and(|lines| quoted_once(lines, &finding.evidence))
                {
                    finding.triage = ReviewTriage::Intended;
                }
                findings.push(finding);
            }
            Err(_) => dropped += 1,
        }
    }
    (findings, dropped)
}

/// Puts what was raised so far into the run, so that a process that dies keeps it. Returns how many
/// candidates did not pass.
async fn publish(ctx: &RunContext<'_>, candidates: impl FnOnce() -> Vec<Candidate>) -> usize {
    let _turn = ctx.publishing.lock().await;
    let (mut findings, dropped) = check_candidates(ctx, &candidates()).await;
    let mut run = ctx.run();
    // What the person decided while reviewers were still reading stays.
    for finding in &mut findings {
        if let Some(known) = run.findings.iter().find(|known| known.id == finding.id) {
            finding.triage = known.triage;
        }
    }
    // Reviewers of different lenses and models raise the same defect: verify it once.
    run.findings = merge::merge_findings(&findings);
    dropped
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
        on_event: None,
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
    let known: Vec<String> = ctx
        .decisions
        .iter()
        .map(|item| format!("{}: {}", item.file, item.title))
        .collect();
    let full_diff = ctx.save_diff().await;
    let stage = reviewers::run_reviewers(ctx, &plans, &known, full_diff.as_deref()).await;
    let dropped = publish(ctx, || stage.candidates.clone()).await;
    let verify = {
        let mut run = ctx.run();
        if dropped > 0 {
            note(&mut run, ReviewNoteCode::Dropped, Some(dropped.to_string()));
        }
        let verify =
            run.mode != ReviewMode::Single && !run.findings.is_empty() && !ctx.signal.is_aborted();
        if verify {
            run.stage = ReviewStage::Verify;
        }
        verify
    };
    if verify {
        ctx.save().await;
        verifiers::run_verifiers(ctx).await;
    }
    {
        let mut run = ctx.run();
        run.findings = merge::merge_findings(&run.findings);
    }
    same::fold_same_defects(ctx).await;
    let swarm = {
        let mut run = ctx.run();
        let unread = coverage::finish_coverage(&mut run, ctx.scope, &stage);
        let (score, verdict) = score_findings(&run.findings, run.mode);
        run.score = Some(f64::from(score));
        run.verdict = Some(verdict);
        // Code that nobody was given is as unread as a file that a reviewer left out.
        let cut = run.notes.iter().any(|note| {
            matches!(
                note.code,
                ReviewNoteCode::DiffTruncated | ReviewNoteCode::FilesCapped
            )
        });
        let large = ctx
            .scope
            .skipped
            .iter()
            .any(|file| file.reason == ReviewSkipReason::Large);
        run.incomplete = stage.failed > 0 || unread > 0 || cut || large || ctx.signal.is_aborted();
        run.mode == ReviewMode::Swarm
    };
    if swarm && !ctx.signal.is_aborted() {
        run_judge(ctx).await;
    }
    let id = ctx.run().id.clone();
    ctx.storage.remove_diff(&id).await;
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
    let id = lock(run).id.clone();
    let round = storage.round(&target, scope.base.as_deref(), &id).await;
    lock(run).round = round;
    if scope.files.is_empty() && scope.deleted.is_empty() {
        return Err(Error::invalid("There is nothing to review in this target."));
    }
    let ctx = RunContext {
        deps,
        storage,
        run,
        scope: &scope,
        signal,
        decisions: storage.dismissals().await,
        sources: Mutex::default(),
        publishing: tokio::sync::Mutex::default(),
    };
    for file in &scope.files {
        ctx.source(&file.path).await;
    }
    review(&ctx).await;
    Ok(())
}

/// Never fails: an error ends the run as failed, a stop ends it as stopped with everything
/// verified so far kept. False when the finished run did not reach the disk; it then says why.
pub(crate) async fn execute_review_run(
    deps: &ReviewDeps,
    storage: &Storage,
    reader: &SessionFactsReader,
    run: &SharedRun,
    signal: &Abort,
) -> bool {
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
    let Err(error) = storage.save(run).await else {
        return true;
    };
    let words = format!("This review could not be saved: {}", error.message);
    lock(run).error = Some(clip_redacted(&words, ERROR_LENGTH));
    false
}
