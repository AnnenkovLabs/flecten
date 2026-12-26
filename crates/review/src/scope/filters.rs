//! Which files of a project reviewers read.

use std::path::Path;

use fl_base::Result;
use fl_proto_services::review_run::ReviewSkipReason;
use fl_workspace::{
    SEARCH_IGNORED_FILES, is_binary_extension, is_ignored_path, list_workspace_files,
};

const MAX_FILE_BYTES: u64 = 256 * 1024;
pub(crate) const MAX_REVIEW_FILES: usize = 400;
const LISTED_LIMIT: usize = 5000;

const JUNK_FILES: [&str; 2] = [".ds_store", "thumbs.db"];
const GENERATED_ENDINGS: [&str; 5] = [".min.js", ".min.css", ".js.map", ".css.map", ".d.ts.map"];

/// Why a path is left out of a review, or nothing when reviewers should read it.
pub(crate) fn classify_path_skip(path: &str) -> Option<ReviewSkipReason> {
    if is_ignored_path(path) {
        return Some(ReviewSkipReason::Vendored);
    }
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    if JUNK_FILES.contains(&name.as_str()) {
        Some(ReviewSkipReason::Binary)
    } else if SEARCH_IGNORED_FILES.contains(&name.as_str()) {
        Some(ReviewSkipReason::Lock)
    } else if name.contains(".generated.") || GENERATED_ENDINGS.iter().any(|e| name.ends_with(e)) {
        Some(ReviewSkipReason::Generated)
    } else if is_binary_extension(path) {
        Some(ReviewSkipReason::Binary)
    } else {
        None
    }
}

/// Files of the project, sorted. Dependency and build folders are never listed.
pub(crate) async fn list_project_files(cwd: &Path) -> Result<Vec<String>> {
    let mut files = list_workspace_files(cwd.to_owned()).await?.files;
    files.truncate(LISTED_LIMIT);
    Ok(files)
}

/// The project files reviewers would read.
pub(crate) async fn reviewable_files(cwd: &Path) -> Result<Vec<String>> {
    let mut files = list_project_files(cwd).await?;
    files.retain(|path| classify_path_skip(path).is_none());
    Ok(files)
}

pub(super) async fn is_file_too_large(path: &Path) -> Option<ReviewSkipReason> {
    match tokio::fs::metadata(path).await {
        Ok(info) if !info.is_file() => Some(ReviewSkipReason::Missing),
        Ok(info) if info.len() > MAX_FILE_BYTES => Some(ReviewSkipReason::Large),
        Ok(_) => None,
        Err(_) => Some(ReviewSkipReason::Missing),
    }
}
