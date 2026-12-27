//! The whole of one pull request, from the answer to the detail query.

use std::collections::HashMap;

use fl_base::Result;
use fl_proto::Validate;
use fl_proto_services::git::{
    MergeMethod, PullChecks, PullDetail, PullReview, PullThread, PullVerdict,
};

use super::Workflow;
use super::api::unexpected;
use super::map;
use super::responses::{Check, Comment, Detail, DetailRepository, ReviewState};

pub(super) fn workflow(check: &Check) -> Option<(String, Workflow)> {
    let Check::CheckRun {
        id, check_suite, ..
    } = check
    else {
        return None;
    };
    let url = url::Url::parse(&check_suite.as_ref()?.workflow_run.as_ref()?.url).ok()?;
    let mut parts = url.path().split('/').filter(|part| !part.is_empty());
    let (owner, name) = (parts.next()?, parts.next()?);
    let (actions, runs, run) = (parts.next()?, parts.next()?, parts.next()?);
    let numbered = run.parse::<u64>().is_ok();
    (actions == "actions" && runs == "runs" && numbered).then(|| {
        let workflow = Workflow {
            repo: format!("{owner}/{name}"),
            id: run.to_owned(),
        };
        (id.clone(), workflow)
    })
}

fn methods(repository: &DetailRepository) -> Vec<MergeMethod> {
    let allowed = [
        (repository.merge_commit_allowed, MergeMethod::Merge),
        (repository.squash_merge_allowed, MergeMethod::Squash),
        (repository.rebase_merge_allowed, MergeMethod::Rebase),
    ];
    let mut methods: Vec<MergeMethod> = allowed
        .into_iter()
        .filter_map(|(on, method)| on.then_some(method))
        .collect();
    let preferred = methods.iter().position(|method| {
        method.as_str().to_uppercase() == repository.viewer_default_merge_method
    });
    if let Some(preferred) = preferred {
        methods[..=preferred].rotate_right(1);
    }
    methods
}

pub(super) fn detail(
    repository: &DetailRepository,
    pull: &Detail,
    checks: &[Check],
    running: bool,
) -> Result<PullDetail> {
    let checks: Vec<_> = checks.iter().map(map::check).collect();
    let summary = match map::check_summary(&checks) {
        PullChecks::Passing | PullChecks::None if running => PullChecks::Pending,
        summary => summary,
    };
    let threads: Vec<PullThread> = pull
        .review_threads
        .present()
        .map(|thread| PullThread {
            id: thread.id.clone(),
            path: thread.path.clone(),
            line: thread.line,
            resolved: thread.is_resolved,
            outdated: thread.is_outdated,
            hunk: thread
                .first_comment
                .present()
                .next()
                .map(|first| first.diff_hunk.clone())
                .unwrap_or_default(),
            comments: thread.comments.present().map(map::comment).collect(),
        })
        .collect();
    let reviews = pull.reviews.iter().flat_map(|reviews| reviews.present());
    let reviews = reviews
        .filter_map(|review| {
            let verdict = match review.state {
                ReviewState::Approved => PullVerdict::Approved,
                ReviewState::ChangesRequested => PullVerdict::ChangesRequested,
                ReviewState::Commented => PullVerdict::Commented,
                ReviewState::Dismissed => PullVerdict::Dismissed,
                ReviewState::Pending => return None,
            };
            Some(PullReview {
                comment: map::comment(&review.comment),
                verdict,
            })
        })
        .collect();
    let reviewers = pull
        .review_requests
        .iter()
        .flat_map(|requests| requests.present());
    let reviewers = reviewers
        .filter_map(|request| {
            let reviewer = request.requested_reviewer.as_ref()?;
            match (&reviewer.login, &reviewer.organization, &reviewer.slug) {
                (Some(login), ..) if !login.is_empty() => Some(login.clone()),
                (_, Some(organization), Some(slug)) if !slug.is_empty() => {
                    Some(format!("{}/{slug}", organization.login))
                }
                _ => None,
            }
        })
        .collect();
    let labels = pull.labels.iter().flat_map(|labels| labels.present());
    let unresolved = threads.iter().filter(|thread| !thread.resolved).count() as u64;
    let truncated = pull.review_threads.more()
        || pull.reviews.as_ref().is_some_and(|list| list.more())
        || pull.comments.more()
        || pull.labels.as_ref().is_some_and(|list| list.more())
        || pull
            .review_requests
            .as_ref()
            .is_some_and(|list| list.more())
        || pull
            .review_threads
            .present()
            .any(|thread| thread.comments.more());
    let mut result = PullDetail {
        pull: map::pull(&pull.fields, summary, unresolved)?,
        body: pull.body.clone(),
        labels: labels.map(|label| label.name.clone()).collect(),
        reviewers,
        checks,
        threads,
        reviews,
        comments: pull.comments.present().map(map::comment).collect(),
        methods: methods(repository),
        can_write: matches!(
            repository.viewer_permission.as_deref(),
            Some("ADMIN" | "MAINTAIN" | "WRITE")
        ),
        auto_merge: pull.auto_merge_request.is_some(),
        truncated,
    };
    result.validate("detail").map_err(|_| unexpected())?;
    Ok(result)
}

pub(super) fn associations(pull: &Detail) -> HashMap<String, String> {
    let reviews = pull.reviews.iter().flat_map(|reviews| reviews.present());
    let reviews = reviews.filter(|review| review.state != ReviewState::Pending);
    let threads = pull
        .review_threads
        .present()
        .flat_map(|thread| thread.comments.present());
    let all = pull
        .comments
        .present()
        .chain(reviews.map(|review| &review.comment))
        .chain(threads);
    let trusted = |entry: &&Comment| {
        entry
            .author
            .as_ref()
            .is_some_and(|author| author.kind == "Bot")
            || matches!(
                entry.author_association.as_str(),
                "OWNER" | "MEMBER" | "COLLABORATOR"
            )
    };
    all.filter(trusted)
        .map(|entry| (entry.id.clone(), entry.updated_at.clone()))
        .collect()
}
