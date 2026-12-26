//! What the Review tab shows before a run.

use std::path::Path;

use fl_base::{Abort, Result};
use fl_proto_services::review::ReviewPresetKind;
use fl_proto_services::review_run::{
    ReviewOverview, ReviewPreset, ReviewPresetIssue, ReviewSessionRef,
};

use crate::scope::refs::{is_git_repo, resolve_preset};
use crate::scope::{change_stats, classify_path_skip, git_line, list_project_files};
use crate::sessions::SessionFactsReader;

const SESSIONS_SHOWN: usize = 6;

async fn preset_info(
    cwd: &Path,
    kind: ReviewPresetKind,
    repo: bool,
    signal: &Abort,
) -> ReviewPreset {
    let mut preset = ReviewPreset {
        kind,
        issue: Some(ReviewPresetIssue::NoGit),
        files: 0,
        additions: 0,
        deletions: 0,
        commits: None,
        detail: None,
    };
    if !repo {
        return preset;
    }
    match resolve_preset(cwd, kind, signal).await {
        Err(unavailable) => {
            preset.issue = Some(unavailable.issue);
            preset.detail = unavailable.detail;
        }
        Ok(range) => {
            let stats = change_stats(cwd, &range, signal).await;
            preset.issue = (stats.files == 0).then_some(ReviewPresetIssue::Empty);
            preset.files = stats.files;
            preset.additions = stats.additions;
            preset.deletions = stats.deletions;
            preset.commits = range.commits;
            preset.detail = range.detail;
        }
    }
    preset
}

pub(crate) async fn build_overview(
    cwd: &Path,
    reader: &SessionFactsReader,
    active_run_id: Option<String>,
) -> Result<ReviewOverview> {
    let signal = Abort::new();
    let repo = is_git_repo(cwd, &signal).await;
    let branch = async {
        match repo {
            true => git_line(cwd, &["branch", "--show-current"], &signal).await,
            false => None,
        }
    };
    let presets = futures_util::future::join_all(
        ReviewPresetKind::ALL
            .iter()
            .map(|kind| preset_info(cwd, *kind, repo, &signal)),
    );
    let (branch, presets, sessions, files) = tokio::join!(
        branch,
        presets,
        reader.recent(SESSIONS_SHOWN),
        list_project_files(cwd)
    );
    let sessions = sessions
        .into_iter()
        .map(|item| ReviewSessionRef {
            id: item.id,
            title: item.title,
            updated_at: item.updated_at,
            files: item.files.len() as u64,
        })
        .collect();
    let project_files = files?
        .iter()
        .filter(|path| classify_path_skip(path).is_none())
        .count() as u64;
    Ok(ReviewOverview {
        git: repo,
        branch,
        presets,
        sessions,
        project_files,
        rules: cwd.join("REVIEW.md").exists(),
        active_run_id,
    })
}
