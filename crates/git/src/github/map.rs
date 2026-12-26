//! From what GitHub says to what the panel and the agent see.

use fl_base::Result;
use fl_proto::Validate;
use fl_proto_services::git::{
    Pull, PullCheck, PullCheckState, PullChecks, PullComment, PullMergeState, PullReviewState,
    PullState,
};

use super::api::unexpected;
use super::responses::{Check, Comment, Decision, PullFields, State, Summary};

const FAILED: [&str; 6] = [
    "FAILURE",
    "ERROR",
    "TIMED_OUT",
    "CANCELLED",
    "STARTUP_FAILURE",
    "STALE",
];
const PASSED: [&str; 3] = ["SUCCESS", "SKIPPED", "NEUTRAL"];

fn merge(pull: &PullFields) -> PullMergeState {
    if pull.mergeable == "CONFLICTING" {
        return PullMergeState::Conflicting;
    }
    match pull.merge_state_status.as_str() {
        "BEHIND" => PullMergeState::Behind,
        "BLOCKED" => PullMergeState::Blocked,
        "CLEAN" | "HAS_HOOKS" | "UNSTABLE" => PullMergeState::Clean,
        _ => PullMergeState::Unknown,
    }
}

pub(super) fn pull(fields: &PullFields, checks: PullChecks, unresolved: u64) -> Result<Pull> {
    let mut pull = Pull {
        repo: fields.repository.name_with_owner.clone(),
        number: fields.number,
        title: fields.title.clone(),
        url: fields.url.clone(),
        author: fields
            .author
            .as_ref()
            .map(|author| author.login.clone())
            .unwrap_or_default(),
        state: match fields.state {
            State::Open => PullState::Open,
            State::Closed => PullState::Closed,
            State::Merged => PullState::Merged,
        },
        draft: fields.is_draft,
        head: fields.head_ref_name.clone(),
        head_sha: fields.head_ref_oid.clone(),
        base: fields.base_ref_name.clone(),
        checks,
        review: match fields.review_decision {
            Some(Decision::Approved) => PullReviewState::Approved,
            Some(Decision::ChangesRequested) => PullReviewState::ChangesRequested,
            Some(Decision::ReviewRequired) => PullReviewState::Required,
            None => PullReviewState::None,
        },
        merge: merge(fields),
        unresolved,
        insertions: fields.additions,
        deletions: fields.deletions,
        updated_at: fields.updated_at.clone(),
    };
    pull.validate("pull").map_err(|_| unexpected())?;
    Ok(pull)
}

fn check_state(check: &Check) -> PullCheckState {
    match check {
        Check::StatusContext { state, .. } if state == "SUCCESS" => PullCheckState::Passed,
        Check::StatusContext { state, .. } if FAILED.contains(&state.as_str()) => {
            PullCheckState::Failed
        }
        Check::StatusContext { .. } => PullCheckState::Pending,
        Check::CheckRun { conclusion, .. } => match conclusion.as_deref() {
            Some("SUCCESS") => PullCheckState::Passed,
            Some("NEUTRAL" | "SKIPPED") => PullCheckState::Skipped,
            Some("ACTION_REQUIRED") => PullCheckState::ActionRequired,
            Some("FAILURE" | "TIMED_OUT" | "CANCELLED" | "STARTUP_FAILURE" | "STALE") => {
                PullCheckState::Failed
            }
            _ => PullCheckState::Pending,
        },
    }
}

fn filled(text: &Option<String>) -> Option<String> {
    text.clone().filter(|text| !text.is_empty())
}

pub(super) fn check(entry: &Check) -> PullCheck {
    let state = check_state(entry);
    match entry {
        Check::CheckRun {
            id,
            name,
            summary,
            details_url,
            url,
            started_at,
            completed_at,
            is_required,
            ..
        } => PullCheck {
            id: id.clone(),
            name: name.clone(),
            state,
            required: *is_required,
            url: details_url
                .clone()
                .or_else(|| url.clone())
                .filter(|url| !url.is_empty()),
            description: filled(summary),
            started_at: filled(started_at),
            finished_at: filled(completed_at),
        },
        Check::StatusContext {
            id,
            context,
            description,
            target_url,
            created_at,
            is_required,
            ..
        } => PullCheck {
            id: id.clone(),
            name: context.clone(),
            state,
            required: *is_required,
            url: filled(target_url),
            description: filled(description),
            started_at: filled(created_at),
            finished_at: None,
        },
    }
}

pub(super) fn check_summary(checks: &[PullCheck]) -> PullChecks {
    let any = |states: &[PullCheckState]| checks.iter().any(|check| states.contains(&check.state));
    if any(&[PullCheckState::Failed]) {
        PullChecks::Failing
    } else if any(&[PullCheckState::Pending, PullCheckState::ActionRequired]) {
        PullChecks::Pending
    } else if checks.is_empty() {
        PullChecks::None
    } else {
        PullChecks::Passing
    }
}

/// A pull request of a list, where checks come as counts.
pub(super) fn summary(entry: &Summary) -> Result<Pull> {
    let rollup = entry
        .commits
        .present()
        .next()
        .and_then(|node| node.commit.status_check_rollup.as_ref());
    let states: Vec<&str> = rollup
        .into_iter()
        .flat_map(|rollup| {
            let contexts = &rollup.contexts;
            contexts
                .check_run_counts_by_state
                .iter()
                .chain(&contexts.status_context_counts_by_state)
        })
        .filter(|entry| entry.count > 0)
        .map(|entry| entry.state.as_str())
        .collect();
    let checks = if states.iter().any(|state| FAILED.contains(state)) {
        PullChecks::Failing
    } else if states.iter().any(|state| !PASSED.contains(state)) {
        PullChecks::Pending
    } else if states.is_empty() {
        PullChecks::None
    } else {
        PullChecks::Passing
    };
    let unresolved = entry
        .review_threads
        .present()
        .filter(|thread| !thread.is_resolved)
        .count();
    pull(&entry.fields, checks, unresolved as u64)
}

pub(super) fn comment(entry: &Comment) -> PullComment {
    let author = entry.author.as_ref();
    PullComment {
        id: entry.id.clone(),
        author: author
            .map(|author| author.login.clone())
            .unwrap_or_default(),
        bot: author.is_some_and(|author| author.kind == "Bot"),
        body: entry.body.clone(),
        url: entry.url.clone(),
        created_at: entry.created_at.clone(),
    }
}
