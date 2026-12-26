//! Turns a target into the files reviewers cover.

use std::collections::HashSet;
use std::path::Path;

use fl_base::strings::{locale_compare, trim};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_proto_services::review::{ReviewPresetKind, ReviewTarget};
use fl_proto_services::review_run::{ReviewNote, ReviewNoteCode, ReviewScopeKind, ReviewSkipped};

use super::change::{change_intent, dirty_overlap, project_rules, read_change};
use super::filters::{MAX_REVIEW_FILES, classify_path_skip, is_file_too_large, list_project_files};
use super::patterns::select_paths;
use super::refs::{
    ChangeRange, commit_of, is_git_repo, resolve_preset, resolve_range, short_revision,
};
use super::{ReviewScope, ScopeFile, skipped};
use crate::sessions::SessionFactsReader;
use crate::text::clip;

const SESSION_FILES: usize = 200;
const SESSION_INTENT: usize = 6000;

/// Finds the path patterns that hold a scope the user described in words.
pub(crate) type BriefFinder<'a> =
    Box<dyn FnOnce(String) -> BoxFuture<'a, Result<Vec<String>>> + Send + 'a>;

#[derive(Default)]
struct AreaRead {
    files: Vec<ScopeFile>,
    skipped: Vec<ReviewSkipped>,
    notes: Vec<ReviewNote>,
}

fn rules_note() -> ReviewNote {
    ReviewNote {
        code: ReviewNoteCode::Rules,
        detail: None,
    }
}

/// Files reviewed as they stand: there is no diff and the whole file is in scope.
async fn read_area(cwd: &Path, paths: &[String]) -> AreaRead {
    let mut area = AreaRead::default();
    let mut beyond = 0;
    for path in paths {
        if let Some(reason) = classify_path_skip(path) {
            area.skipped.push(skipped(path.clone(), reason));
        } else if area.files.len() >= MAX_REVIEW_FILES {
            beyond += 1;
        } else if let Some(reason) = is_file_too_large(&cwd.join(path)).await {
            area.skipped.push(skipped(path.clone(), reason));
        } else {
            area.files.push(ScopeFile::present(path.clone()));
        }
    }
    if beyond > 0 {
        let detail = Some(format!(
            "{} > {MAX_REVIEW_FILES}",
            MAX_REVIEW_FILES + beyond
        ));
        area.notes.push(ReviewNote {
            code: ReviewNoteCode::FilesCapped,
            detail,
        });
    }
    area
}

async fn area_scope(cwd: &Path, paths: &[String], signal: &Abort) -> ReviewScope {
    let mut area = read_area(cwd, paths).await;
    let rules = project_rules(cwd, None, signal).await;
    if !trim(&rules).is_empty() {
        area.notes.push(rules_note());
    }
    ReviewScope {
        kind: ReviewScopeKind::Area,
        base: None,
        head: None,
        detail: None,
        files: area.files,
        deleted: Vec::new(),
        skipped: area.skipped,
        intent: String::new(),
        rules,
        notes: area.notes,
    }
}

async fn change_scope(cwd: &Path, range: ChangeRange, signal: &Abort) -> Result<ReviewScope> {
    let read = read_change(cwd, &range, None, signal).await?;
    let (intent, rules, overlap, base, head) = tokio::join!(
        change_intent(cwd, &range, signal),
        project_rules(cwd, Some(&range.base), signal),
        dirty_overlap(cwd, &range, &read.files, signal),
        short_revision(cwd, Some(&range.base), signal),
        short_revision(cwd, range.head.as_deref(), signal),
    );
    let mut notes = read.notes;
    if overlap > 0 {
        let detail = Some(overlap.to_string());
        notes.push(ReviewNote {
            code: ReviewNoteCode::DirtyOverlap,
            detail,
        });
    }
    if !trim(&rules).is_empty() {
        notes.push(rules_note());
    }
    Ok(ReviewScope {
        kind: ReviewScopeKind::Change,
        base,
        head,
        detail: range.detail,
        files: read.files,
        deleted: read.deleted,
        skipped: read.skipped,
        intent,
        rules,
        notes,
    })
}

/// The work of one agent session: its files that differ from HEAD are a change, the committed
/// ones are reviewed as they stand, and the requests are the intent.
async fn session_scope(
    cwd: &Path,
    session_id: &str,
    reader: &SessionFactsReader,
    signal: &Abort,
) -> Result<ReviewScope> {
    let facts = reader.facts(session_id, "").await;
    let mut written = reader.existing(&facts);
    written.truncate(SESSION_FILES);
    if written.is_empty() {
        return Err(Error::invalid("This session left no files to review."));
    }
    let head = if is_git_repo(cwd, signal).await {
        commit_of(cwd, "HEAD", signal).await
    } else {
        None
    };
    let change = match &head {
        Some(head) => {
            let range = ChangeRange {
                base: head.clone(),
                untracked: true,
                ..ChangeRange::default()
            };
            read_change(cwd, &range, Some(&written), signal).await?
        }
        None => Default::default(),
    };
    let taken: HashSet<&str> = change
        .files
        .iter()
        .map(|file| file.path.as_str())
        .chain(change.skipped.iter().map(|item| item.path.as_str()))
        .collect();
    let rest: Vec<String> = written
        .iter()
        .filter(|path| !taken.contains(path.as_str()))
        .cloned()
        .collect();
    let area = read_area(cwd, &rest).await;
    let rules = project_rules(cwd, head.as_deref(), signal).await;
    let mut notes = change.notes;
    notes.extend(area.notes);
    if !trim(&rules).is_empty() {
        notes.push(rules_note());
    }
    let changed = !change.files.is_empty();
    let mut files = change.files;
    files.extend(area.files);
    files.sort_by(|a, b| locale_compare(&a.path, &b.path));
    let mut skipped = change.skipped;
    skipped.extend(area.skipped);
    let base = match changed {
        true => short_revision(cwd, head.as_deref(), signal).await,
        false => None,
    };
    Ok(ReviewScope {
        kind: if changed {
            ReviewScopeKind::Change
        } else {
            ReviewScopeKind::Area
        },
        base,
        head: None,
        detail: None,
        files,
        deleted: Vec::new(),
        skipped,
        intent: clip(&facts.prompts.join("\n\n"), SESSION_INTENT),
        rules,
        notes,
    })
}

async fn chosen(cwd: &Path, patterns: &[String], none: &str) -> Result<Vec<String>> {
    let chosen = select_paths(patterns, &list_project_files(cwd).await?);
    if chosen.is_empty() {
        return Err(Error::invalid(none));
    }
    Ok(chosen)
}

/// A described scope needs `find_brief`: an agent turns the words into patterns, code keeps
/// real files.
pub(crate) async fn resolve_review_scope(
    cwd: &Path,
    target: &ReviewTarget,
    reader: &SessionFactsReader,
    signal: &Abort,
    find_brief: BriefFinder<'_>,
) -> Result<ReviewScope> {
    let preset = match target {
        ReviewTarget::Project => {
            return Ok(area_scope(cwd, &list_project_files(cwd).await?, signal).await);
        }
        ReviewTarget::Paths { paths, .. } => {
            let paths = chosen(cwd, paths, "No project files match these paths.").await?;
            return Ok(area_scope(cwd, &paths, signal).await);
        }
        ReviewTarget::Brief { text } => {
            let patterns = find_brief(text.clone()).await?;
            let paths = chosen(cwd, &patterns, "No project files match this description.").await?;
            return Ok(area_scope(cwd, &paths, signal).await);
        }
        ReviewTarget::Session { session_id, .. } => {
            return session_scope(cwd, session_id, reader, signal).await;
        }
        ReviewTarget::Range { from, to } => {
            if !is_git_repo(cwd, signal).await {
                return Err(Error::invalid("This folder is not a git repository."));
            }
            let range = resolve_range(cwd, from, to.as_deref(), signal).await?;
            return change_scope(cwd, range, signal).await;
        }
        ReviewTarget::Uncommitted => ReviewPresetKind::Uncommitted,
        ReviewTarget::LastCommit => ReviewPresetKind::LastCommit,
        ReviewTarget::Unpushed => ReviewPresetKind::Unpushed,
        ReviewTarget::Branch => ReviewPresetKind::Branch,
        ReviewTarget::SinceRelease => ReviewPresetKind::SinceRelease,
    };
    let range = resolve_preset(cwd, preset, signal)
        .await
        .map_err(|unavailable| {
            let issue = unavailable.issue.as_str();
            Error::invalid(format!("This review target is not available: {issue}."))
        })?;
    change_scope(cwd, range, signal).await
}
