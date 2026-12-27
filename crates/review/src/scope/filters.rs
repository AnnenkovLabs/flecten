//! Which files of a project reviewers read.

use std::path::Path;

use fl_base::Result;
use fl_ports::is_env_file;
use fl_proto_services::review_run::ReviewSkipReason;
use fl_workspace::{
    SEARCH_IGNORED_FILES, is_binary_extension, is_ignored_path, list_workspace_files,
};

pub(super) const MAX_FILE_BYTES: u64 = 256 * 1024;
pub(crate) const MAX_REVIEW_FILES: usize = 400;
const LISTED_LIMIT: usize = 5000;

const JUNK_FILES: [&str; 2] = [".ds_store", "thumbs.db"];
/// Files that hold keys by their purpose. Their content goes to no model.
const SECRET_FILES: [&str; 9] = [
    "credentials",
    "credentials.json",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".pgpass",
    ".git-credentials",
    ".htpasswd",
    "service-account.json",
];
const KEY_ENDINGS: [&str; 7] = [".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".ppk"];
const GENERATED_ENDINGS: [&str; 5] = [".min.js", ".min.css", ".js.map", ".css.map", ".d.ts.map"];

/// Why a path is left out of a review, or nothing when reviewers should read it.
pub(crate) fn classify_path_skip(path: &str) -> Option<ReviewSkipReason> {
    if is_ignored_path(path) {
        return Some(ReviewSkipReason::Vendored);
    }
    classify_file_skip(path)
}

fn is_key_file(name: &str) -> bool {
    ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].contains(&name)
        || KEY_ENDINGS.iter().any(|ending| name.ends_with(ending))
}

/// The same by the file itself. A file git tracks is read in any folder.
pub(crate) fn classify_file_skip(path: &str) -> Option<ReviewSkipReason> {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    if is_env_file(&name) || SECRET_FILES.contains(&name.as_str()) || is_key_file(&name) {
        Some(ReviewSkipReason::Secret)
    } else if JUNK_FILES.contains(&name.as_str()) {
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

/// Files of the project, sorted, and whether the list was cut short. Dependency and build folders
/// are never listed.
pub(crate) async fn list_project_files(cwd: &Path) -> Result<(Vec<String>, bool)> {
    let listed = list_workspace_files(cwd.to_owned()).await?;
    let mut files = listed.files;
    let limited = listed.limited || files.len() > LISTED_LIMIT;
    files.truncate(LISTED_LIMIT);
    Ok((files, limited))
}

/// The project files reviewers would read.
pub(crate) async fn reviewable_files(cwd: &Path) -> Result<Vec<String>> {
    let (mut files, _) = list_project_files(cwd).await?;
    files.retain(|path| classify_path_skip(path).is_none());
    Ok(files)
}

pub(super) async fn is_file_too_large(path: &Path) -> Option<ReviewSkipReason> {
    match tokio::fs::metadata(path).await {
        // A folder a diff names is a submodule.
        Ok(info) if info.is_dir() => Some(ReviewSkipReason::Submodule),
        Ok(info) if !info.is_file() => Some(ReviewSkipReason::Missing),
        Ok(info) if info.len() > MAX_FILE_BYTES => Some(ReviewSkipReason::Large),
        Ok(_) => None,
        Err(_) => Some(ReviewSkipReason::Missing),
    }
}
