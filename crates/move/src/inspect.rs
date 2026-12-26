//! What a folder holds that may not travel, or travels only on request.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use fl_base::paths::{canonical_existing_path, resolve_from};
use fl_base::{Abort, Error, Result, task};
use fl_exec::sandbox::{INCLUDE_FILE, nul_fields};
use fl_proto_services::moves::MoveErrorCode;

use crate::error::move_error;
use crate::folder::STATE_FOLDERS;
use crate::folder_state::Folder;
use crate::git::{Git, zero_ended};

const MAX_FOLDER_FILES: usize = 20_000;

/// Gitlinks of the snapshot must be known to a remote of their submodule and unchanged. Answers
/// whether there is any.
pub(crate) async fn check_submodules(folder: &Folder, index_file: Option<&Path>) -> Result<bool> {
    let git = match index_file {
        Some(file) => folder.git.with_env("GIT_INDEX_FILE", file),
        None => folder.git.clone(),
    };
    let mut found = false;
    for entry in git.list(&["ls-files", "-s", "-z"]).await? {
        let Some((info, path)) = entry
            .strip_prefix("160000 ")
            .and_then(|rest| rest.split_once('\t'))
        else {
            continue;
        };
        found = true;
        let commit = info.split(' ').next().unwrap_or_default();
        let inside = folder.top.join(path);
        // Never checked out here: nothing of it exists only here.
        if !inside.join(".git").exists() {
            continue;
        }
        let sub = Git::new(&inside, git.abort());
        let dirty = sub
            .run(&["status", "--porcelain", "--ignore-submodules=none"])
            .await?;
        let contains = format!("--contains={commit}");
        let remote = sub
            .try_run(&["for-each-ref", "--count=1", &contains, "refs/remotes"])
            .await?;
        if !dirty.is_empty() || remote.is_none_or(|refs| refs.is_empty()) {
            let message = format!("The submodule {path} has work that exists only here.");
            return Err(move_error(MoveErrorCode::Submodule, &message));
        }
    }
    Ok(found)
}

/// Ignored files the project lists in `.worktreeinclude`: they travel only on request.
pub(crate) async fn includable(folder: &Folder) -> Result<Vec<String>> {
    let include = folder.top.join(INCLUDE_FILE);
    if !include.exists() {
        return Ok(Vec::new());
    }
    let from = format!("--exclude-from={}", include.display());
    let listed = folder
        .git
        .list(&["ls-files", "--others", "--ignored", &from, "-z"])
        .await?;
    if listed.is_empty() {
        return Ok(Vec::new());
    }
    // Exit code 1 only says that none of the paths is ignored.
    let args = ["check-ignore", "-z", "--stdin"];
    let ignored = folder.git.output(&args, Some(zero_ended(&listed))).await?;
    Ok(nul_fields(&ignored.text())
        .into_iter()
        .filter(|path| !path.split('/').any(|part| STATE_FOLDERS.contains(&part)))
        .map(str::to_owned)
        .collect())
}

/// Refuses what a folder without Git cannot carry. Answers how many files would travel.
pub(crate) async fn inspect_folder(folder: &Folder) -> Result<usize> {
    let args = [
        "ls-files",
        "-o",
        "-i",
        "--exclude-standard",
        "--directory",
        "-z",
    ];
    let ignored: HashSet<String> = folder
        .git
        .list(&args)
        .await?
        .into_iter()
        .map(|path| path.strip_suffix('/').map(str::to_owned).unwrap_or(path))
        .collect();
    let walk = Walk {
        top: canonical_existing_path(&folder.top)?,
        folder: folder.top.clone(),
        ignored,
        abort: folder.git.abort().clone(),
    };
    task::blocking(
        "folder inspection",
        Box::new(move || {
            let mut count = 0;
            walk.visit("", &mut count)?;
            Ok(count)
        }),
    )
    .await
}

struct Walk {
    top: PathBuf,
    folder: PathBuf,
    ignored: HashSet<String>,
    abort: Abort,
}

impl Walk {
    fn visit(&self, inside: &str, count: &mut usize) -> Result<()> {
        self.abort.check()?;
        let refuse = |what: String| move_error(MoveErrorCode::Folder, &what);
        let directory = self.folder.join(inside);
        let entries =
            fs::read_dir(&directory).map_err(|error| Error::file("read", &directory, error))?;
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if inside.is_empty() {
                name.clone()
            } else {
                format!("{inside}/{name}")
            };
            if name == ".git" {
                return Err(refuse(format!("{path} is a repository inside the folder.")));
            }
            if STATE_FOLDERS.contains(&name.as_str()) || self.ignored.contains(&path) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                self.visit(&path, count)?;
                continue;
            }
            if kind.is_symlink() {
                let link = self.top.join(&path);
                let target = match canonical_existing_path(&link) {
                    Ok(target) => target,
                    Err(_) => {
                        resolve_from(link.parent().unwrap_or(&self.top), &fs::read_link(&link)?)
                    }
                };
                if !target.starts_with(&self.top) {
                    return Err(refuse(format!("{path} links outside the folder.")));
                }
            } else if !kind.is_file() {
                return Err(refuse(format!("{path} is not a regular file.")));
            }
            *count += 1;
            if *count > MAX_FOLDER_FILES {
                return Err(refuse(format!(
                    "The folder has more than {MAX_FOLDER_FILES} files."
                )));
            }
        }
        Ok(())
    }
}
