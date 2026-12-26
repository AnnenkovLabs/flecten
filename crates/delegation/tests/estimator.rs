use fl_delegation::progress::{
    ProgressObservation as Seen, TaskGate, TaskOutcome, TaskProgressEstimator,
};
use fl_proto::Validate;
use fl_proto::task_progress::{
    EstimateConfidence, TASK_PROGRESS_CAP, TaskAttentionKind, TaskBasis, TaskCheck, TaskEta,
    TaskPhase, TaskProgressStatus, TaskUnit, project_task_progress,
};

fn new() -> TaskProgressEstimator {
    TaskProgressEstimator::new("task", 0, None, 6)
}

fn plan(completed: u64, remaining: u64) -> Seen {
    Seen::Planned {
        completed,
        remaining,
        step: None,
        unit: TaskUnit::Steps,
    }
}

fn edited(path: &str) -> Seen {
    Seen::Edited {
        paths: vec![path.to_owned()],
    }
}

fn approved() -> Seen {
    Seen::Settled {
        outcome: TaskOutcome::Approved,
    }
}

const REVISED: Seen = Seen::Reopened {
    reason: TaskAttentionKind::Revising,
};
const REVIEWED: Seen = Seen::Gate {
    gate: TaskGate::Review,
    passed: true,
};

/// Feeds observations after pauses and records what a client shows around each one.
fn run(steps: Vec<(Seen, i64)>) -> (TaskProgressEstimator, Vec<f64>, i64) {
    let mut task = new();
    let mut shown = vec![0.0];
    let mut now = 0;
    for (seen, after) in steps {
        now += after;
        shown.push(project_task_progress(task.progress(), now).value);
        task.observe(seen, now);
        task.progress()
            .clone()
            .validate("")
            .expect("a valid snapshot");
        shown.push(project_task_progress(task.progress(), now).value);
    }
    (task, shown, now)
}

#[test]
fn the_bar_never_goes_back_when_the_plan_grows_or_work_is_reopened() {
    let (mut task, shown, now) = run(vec![
        (Seen::Activity, 2_000),
        (plan(0, 3), 3_000),
        (edited("a.ts"), 40_000),
        (plan(1, 2), 5_000),
        (plan(1, 6), 60_000),
        (plan(4, 3), 90_000),
        (Seen::Checked { passed: false }, 5_000),
        (Seen::Checked { passed: true }, 20_000),
        (plan(7, 0), 30_000),
        (Seen::Claimed, 1_000),
        (REVISED, 15_000),
        (edited("b.ts"), 30_000),
        (Seen::Checked { passed: true }, 10_000),
        (Seen::Claimed, 1_000),
    ]);
    assert!(
        shown.windows(2).all(|pair| pair[1] >= pair[0] - 1e-12),
        "{shown:?}"
    );
    assert!(shown.iter().all(|value| *value <= TASK_PROGRESS_CAP));
    assert_eq!(task.progress().phase, TaskPhase::Reviewing);
    task.observe(REVIEWED, now);
    task.observe(approved(), now + 1_000);
    let done = task.progress();
    assert_eq!(
        (done.status, done.value, done.confirmed),
        (TaskProgressStatus::Complete, 1.0, 1.0)
    );
    assert!(
        task.observe(Seen::Activity, now + 2_000).is_none(),
        "a settled task takes nothing"
    );
}

#[test]
fn an_approved_task_whose_last_edit_no_check_covered_stops_at_the_cap() {
    let (task, ..) = run(vec![
        (edited("a.ts"), 5_000),
        (Seen::Claimed, 5_000),
        (approved(), 1_000),
    ]);
    assert_eq!(task.progress().status, TaskProgressStatus::Unverified);
    assert_eq!(task.progress().value, TASK_PROGRESS_CAP);
}

#[test]
fn time_alone_never_carries_the_bar_past_the_current_step() {
    let (task, ..) = run(vec![(plan(0, 4), 1_000)]);
    let confirmed = task.progress().confirmed;
    let hours_later = project_task_progress(task.progress(), 36_000_000).value;
    assert!(hours_later > confirmed);
    assert!(hours_later < confirmed + (TASK_PROGRESS_CAP - confirmed) / 4.0);
}

#[test]
fn a_wait_for_the_user_freezes_the_bar_and_the_clock() {
    let kind = TaskAttentionKind::Approval;
    let (mut task, ..) = run(vec![
        (Seen::Activity, 1_000),
        (Seen::Waiting { kind }, 1_000),
    ]);
    let waiting = task.progress().clone();
    assert_eq!(waiting.status, TaskProgressStatus::Waiting);
    assert_eq!(waiting.attention.map(|now| now.kind), Some(kind));
    let later = project_task_progress(&waiting, 600_000);
    assert_eq!(
        (later.value, later.elapsed_ms),
        (waiting.value, waiting.active_ms)
    );
    let resumed = task.observe(Seen::Resumed, 600_000).expect("a change");
    assert_eq!((resumed.active_ms, resumed.attention), (2_000.0, None));
}

#[test]
fn parallel_activities_share_a_round_and_an_estimate_is_bounded_and_no_proof() {
    let mut task = new();
    for _ in 0..20 {
        task.observe(Seen::Activity, 0);
    }
    task.observe(Seen::Round, 100);
    let before = task.progress().clone();
    assert_eq!(
        (before.rounds, before.basis, before.confirmed),
        (1, TaskBasis::Activity, 0.0)
    );
    task.observe(
        Seen::Estimate {
            percent: 95,
            confidence: EstimateConfidence::High,
        },
        100,
    );
    assert!(task.progress().value > before.value);
    assert!(task.progress().value <= before.value + 0.15);
    assert_eq!(
        (task.progress().confirmed, task.progress().basis),
        (0.0, TaskBasis::Model)
    );
    task.observe(
        Seen::Attention {
            kind: TaskAttentionKind::Looping,
            until: None,
        },
        200,
    );
    let stalled = task.progress();
    assert_eq!(project_task_progress(stalled, 60_000).value, stalled.value);
    task.observe(Seen::Claimed, 60_001);
    task.observe(approved(), 60_002);
    assert_eq!(task.progress().status, TaskProgressStatus::Unverified);
    assert_eq!(task.progress().value, 0.95);
}

#[test]
fn a_repeated_report_earns_nothing_and_an_eta_needs_two_samples() {
    let mut task = new();
    let report = |completed| Seen::Planned {
        completed,
        remaining: 5 - completed,
        step: None,
        unit: TaskUnit::Criteria,
    };
    task.observe(report(0), 0);
    task.observe(report(1), 10_000);
    assert_eq!(task.progress().eta, None);
    assert!(task.observe(report(1), 10_001).is_none());
    task.observe(report(2), 30_000);
    let progress = task.progress();
    assert_eq!(progress.basis, TaskBasis::Criteria);
    assert_eq!(
        progress.eta,
        Some(TaskEta {
            low_ms: 30_000.0,
            high_ms: 60_000.0
        })
    );
    task.observe(plan(20, 0), 30_001);
    assert_eq!(
        task.progress().detail.map(|detail| detail.unit),
        Some(TaskUnit::Criteria)
    );
}

#[test]
fn a_revision_invalidates_a_passed_check_even_after_review() {
    let (task, ..) = run(vec![
        (edited("file"), 0),
        (Seen::Checked { passed: true }, 100),
        (Seen::Claimed, 100),
        (REVISED, 100),
        (REVIEWED, 100),
        (approved(), 100),
    ]);
    assert_eq!(task.progress().status, TaskProgressStatus::Unverified);
    assert_eq!(task.progress().check, TaskCheck::Required);
}

#[test]
fn a_task_goes_on_from_its_last_snapshot() {
    let (task, ..) = run(vec![(edited("a.ts"), 1_000), (plan(2, 2), 9_000)]);
    let prior = task.progress().clone();
    let next = TaskProgressEstimator::new("task", 50_000, Some(&prior), 6);
    let next = next.progress();
    assert_eq!(next.revision, prior.revision + 1);
    assert_eq!((next.value, next.confirmed), (prior.value, prior.confirmed));
    assert_eq!(
        (next.started_at, next.active_ms),
        (prior.started_at, prior.active_ms)
    );
    assert_eq!(
        (next.detail, next.check),
        (prior.detail, TaskCheck::Required)
    );
}
