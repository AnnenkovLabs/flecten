//! What changed on a watched pull request since the last look.

use std::collections::HashMap;

use fl_base::redact::redact;
use fl_base::{strings, utf16};
use fl_proto_services::git::{
    PullCheckState, PullChecks, PullComment, PullDetail, PullMergeState, PullState, PullThread,
    PullVerdict,
};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

/// What the last look saw, kept on disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    pub head_sha: String,
    /// Ids of the checks already told about.
    pub failed: Vec<String>,
    pub passing: bool,
    /// Version of each comment, by id.
    pub comments: IndexMap<String, String>,
    pub conflict: bool,
    pub state: PullState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewsKind {
    Check,
    Comment,
    State,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsItem {
    pub text: String,
    pub kind: NewsKind,
    /// The head a check ran on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct News {
    pub seen: Seen,
    pub entries: Vec<NewsItem>,
    /// Merged or closed.
    pub ended: Option<PullState>,
}

fn one_line(text: &str) -> String {
    let flat = text.replace(['\r', '\n', '\u{2028}', '\u{2029}'], " ");
    utf16::head(strings::trim(&flat), 300).to_owned()
}

struct Comments<'a> {
    seen: IndexMap<String, String>,
    viewer: String,
    allowed: &'a HashMap<String, String>,
}

impl Comments<'_> {
    /// Remembers a comment of a member or bot and returns author and text when it is news.
    fn note(&mut self, entry: &PullComment) -> Option<(String, String)> {
        let updated = self.allowed.get(&entry.id);
        if updated.is_none() && !entry.bot {
            return None;
        }
        let version = updated.unwrap_or(&entry.created_at).clone();
        let previous = self.seen.insert(entry.id.clone(), version.clone());
        let skip = entry.author.is_empty()
            || entry.author.to_lowercase() == self.viewer
            || previous == Some(version);
        (!skip).then(|| (one_line(&entry.author), one_line(&redact(&entry.body))))
    }
}

fn general((author, text): (String, String)) -> String {
    format!("{author} commented: \"{text}\"")
}

fn inline(thread: &PullThread, (author, text): (String, String)) -> String {
    let line = thread
        .line
        .map_or_else(|| "unknown".to_owned(), |line| line.to_string());
    let path = one_line(&thread.path);
    let id = one_line(&thread.id);
    format!("{author} commented on {path}:{line}: \"{text}\" (thread {id})")
}

/// Without `before` this is the silent first look. `allowed` holds the comments of members.
pub fn collect_news(
    before: Option<&Seen>,
    detail: &PullDetail,
    viewer: &str,
    allowed: &HashMap<String, String>,
    include_checks: bool,
) -> News {
    let PullDetail { pull, checks, .. } = detail;
    let mut entries = Vec::new();
    let mut emit = |kind: NewsKind, text: String| {
        if before.is_some() {
            let head_sha = (kind == NewsKind::Check).then(|| pull.head_sha.clone());
            entries.push(NewsItem {
                kind,
                text: redact(&text).into_owned(),
                head_sha,
            });
        }
    };
    let same = before.filter(|before| before.head_sha == pull.head_sha);
    let mut failed: IndexSet<String> = same
        .map(|seen| seen.failed.iter().cloned().collect())
        .unwrap_or_default();
    let done = [PullCheckState::Passed, PullCheckState::Skipped];
    // Pending with every check done: a workflow has not ended and more of them will come.
    let passing = pull.checks != PullChecks::Pending
        && !checks.is_empty()
        && checks.iter().all(|check| done.contains(&check.state));
    let was_passing = same.is_some_and(|seen| seen.passing);
    let sha = utf16::head(&pull.head_sha, 7);
    if include_checks {
        for check in checks
            .iter()
            .filter(|check| check.state == PullCheckState::Failed)
        {
            if failed.insert(check.id.clone()) {
                let name = one_line(&check.name);
                emit(
                    NewsKind::Check,
                    format!("Check \"{name}\" failed on {sha}."),
                );
            }
        }
        if passing && !was_passing {
            let count = checks.len();
            emit(
                NewsKind::Check,
                format!("All {count} checks passed on {sha}."),
            );
        }
    }
    let mut comments = Comments {
        seen: before.map(|seen| seen.comments.clone()).unwrap_or_default(),
        viewer: viewer.to_lowercase(),
        allowed,
    };
    for review in &detail.reviews {
        if review.verdict == PullVerdict::Dismissed {
            continue;
        }
        if let Some((author, text)) = comments.note(&review.comment) {
            let told = match review.verdict {
                PullVerdict::Approved => format!("{author} approved the pull request."),
                PullVerdict::ChangesRequested => {
                    format!("{author} requested changes: \"{text}\"")
                }
                _ => general((author, text)),
            };
            emit(NewsKind::Comment, told);
        }
    }
    for thread in &detail.threads {
        for comment in &thread.comments {
            if let Some(found) = comments.note(comment) {
                emit(NewsKind::Comment, inline(thread, found));
            }
        }
    }
    for comment in &detail.comments {
        if let Some(found) = comments.note(comment) {
            emit(NewsKind::Comment, general(found));
        }
    }
    let conflict = pull.merge == PullMergeState::Conflicting;
    if conflict && !before.is_some_and(|seen| seen.conflict) {
        emit(
            NewsKind::State,
            format!("The branch conflicts with {}.", one_line(&pull.base)),
        );
    }
    let ended = (pull.state != PullState::Open).then_some(pull.state);
    if ended.is_some() && before.map(|seen| seen.state) != ended {
        let text = match pull.state {
            PullState::Merged => format!("Merged into {}.", one_line(&pull.base)),
            _ => "Closed without merging.".to_owned(),
        };
        emit(NewsKind::State, text);
    }
    let seen = Seen {
        head_sha: pull.head_sha.clone(),
        failed: failed.into_iter().collect(),
        passing: (include_checks && passing) || was_passing,
        comments: comments.seen,
        conflict,
        state: pull.state,
    };
    News {
        seen,
        entries,
        ended,
    }
}
