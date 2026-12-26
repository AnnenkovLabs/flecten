//! Pull requests as the model reads them.

use fl_proto_services::git::{Pull, PullCheckState, PullComment, PullDetail};

pub(crate) fn summary(pull: &Pull) -> String {
    [
        format!("# {}#{}: {}", pull.repo, pull.number, pull.title),
        String::new(),
        format!("URL: {}", pull.url),
        format!("Author: {}", pull.author),
        format!("State: {}", pull.state.as_str()),
        format!("Draft: {}", pull.draft),
        format!("Base branch: {}", pull.base),
        format!("Head branch: {}", pull.head),
        format!("Head commit: {}", pull.head_sha),
        format!("Checks: {}", pull.checks.as_str()),
        format!("Review: {}", pull.review.as_str()),
        format!("Merge state: {}", pull.merge.as_str()),
        format!("Unresolved threads: {}", pull.unresolved),
        format!("Insertions: {}", pull.insertions),
        format!("Deletions: {}", pull.deletions),
        format!("Updated at: {}", pull.updated_at),
    ]
    .join("\n")
}

fn comment(entry: &PullComment) -> String {
    format!(
        "- Author: {}\n  URL: {}\n  Created at: {}\n  Body: {}",
        entry.author,
        entry.url,
        entry.created_at,
        entry.body.split('\n').collect::<Vec<_>>().join("\n  ")
    )
}

pub(crate) fn detail(value: &PullDetail) -> String {
    let open: Vec<_> = value
        .threads
        .iter()
        .filter(|thread| !thread.resolved)
        .collect();
    let (failed, other): (Vec<_>, Vec<_>) = value
        .checks
        .iter()
        .partition(|check| check.state == PullCheckState::Failed);
    let mut parts = vec![
        summary(&value.pull),
        format!("## Open review threads ({})", open.len()),
    ];
    for thread in &open {
        let line = thread
            .line
            .map_or_else(|| "unknown".to_owned(), |line| line.to_string());
        let mut lines = vec![
            format!("### Thread {}", thread.id),
            format!("Path: {}", thread.path),
            format!("Line: {line}"),
            format!("Outdated: {}", thread.outdated),
            "Diff hunk:".to_owned(),
            thread.hunk.clone(),
        ];
        lines.extend(thread.comments.iter().map(comment));
        parts.push(lines.join("\n"));
    }
    parts.push(format!("## Failed checks ({})", failed.len()));
    for check in failed {
        let mut lines = vec![
            format!("- Name: {}", check.name),
            format!("  ID: {}", check.id),
            format!("  Required: {}", check.required),
        ];
        for (label, field) in [("Description", &check.description), ("URL", &check.url)] {
            if let Some(field) = field.as_ref().filter(|field| !field.is_empty()) {
                lines.push(format!("  {label}: {field}"));
            }
        }
        parts.push(lines.join("\n"));
    }
    parts.push(format!("## Other checks ({})", other.len()));
    for state in [
        PullCheckState::Passed,
        PullCheckState::Skipped,
        PullCheckState::Pending,
        PullCheckState::ActionRequired,
    ] {
        let count = other.iter().filter(|check| check.state == state).count();
        parts.push(format!("- {}: {count}", state.as_str()));
    }
    parts.push(format!(
        "Resolved threads: {}",
        value.threads.len() - open.len()
    ));
    parts.push(format!("## Reviews ({})", value.reviews.len()));
    parts.extend(value.reviews.iter().map(|entry| {
        format!(
            "{}\n  Verdict: {}",
            comment(&entry.comment),
            entry.verdict.as_str()
        )
    }));
    parts.push(format!("## Comments ({})", value.comments.len()));
    parts.extend(value.comments.iter().map(comment));
    let methods: Vec<&str> = value.methods.iter().map(|method| method.as_str()).collect();
    parts.extend([
        "## Details".to_owned(),
        format!("Labels: {}", value.labels.join(", ")),
        format!("Requested reviewers: {}", value.reviewers.join(", ")),
        format!("Merge methods: {}", methods.join(", ")),
        format!("Auto-merge: {}", value.auto_merge),
        format!("Can write: {}", value.can_write),
        format!("Truncated: {}", value.truncated),
        "## Description".to_owned(),
        value.body.clone(),
    ]);
    parts.join("\n\n")
}
