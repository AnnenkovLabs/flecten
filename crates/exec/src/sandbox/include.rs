use std::collections::HashSet;
use std::fs;
use std::path::Path;

use fl_base::{BoxFuture, Error, Result};

use super::git::{GitOptions, failed, git, nul_fields, tail};

/// The list has the name and syntax that other agents use, so one file serves them all.
pub const INCLUDE_FILE: &str = ".worktreeinclude";
const MAX_FILES: usize = 2000;
const MAX_BYTES: u64 = 256 * 1024 * 1024;

/// Copies what a fresh checkout lacks, such as `.env`: files that the include list of `top` names
/// and git ignores. Links are not followed and nothing in `target` is replaced. Returns how many
/// files were copied, and how many the limits left out.
pub fn copy_included<'a>(top: &'a Path, target: &'a Path) -> BoxFuture<'a, Result<(usize, usize)>> {
    Box::pin(async move {
        let include = top.join(INCLUDE_FILE);
        if !include.exists() {
            return Ok((0, 0));
        }
        let exclude_from = format!("--exclude-from={}", include.display());
        let args = ["ls-files", "--others", "--ignored", &exclude_from, "-z"];
        let listed = git(top, &args, GitOptions::default()).await;
        if !listed.ok {
            return Err(failed(format!(
                "{INCLUDE_FILE} could not be used, or it names too many files: {}",
                tail(&listed.stderr)
            )));
        }
        if listed.stdout.is_empty() {
            return Ok((0, 0));
        }
        let candidates = listed.text();
        let options = GitOptions {
            input: Some(listed.stdout),
            ..GitOptions::default()
        };
        // Its exit code 1 only says that none of the paths is ignored.
        let ignored = git(top, &["check-ignore", "-z", "--stdin"], options).await;
        let ignored = ignored.text();
        let ignored: HashSet<&str> = nul_fields(&ignored).into_iter().collect();
        let files = nul_fields(&candidates)
            .into_iter()
            .filter(|path| ignored.contains(path))
            .map(|path| (top.join(path), target.join(path)))
            .collect::<Vec<_>>();
        fl_base::task::blocking("copy into a sandbox", Box::new(move || copy(&files))).await
    })
}

fn copy(files: &[(std::path::PathBuf, std::path::PathBuf)]) -> Result<(usize, usize)> {
    let (mut copied, mut left_out, mut bytes) = (0, 0, 0);
    for (source, target) in files {
        let Ok(info) = fs::symlink_metadata(source) else {
            continue;
        };
        if !info.is_file() || target.exists() {
            continue;
        }
        if copied >= MAX_FILES || bytes + info.len() > MAX_BYTES {
            left_out += 1;
            continue;
        }
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder).map_err(|error| Error::file("create", folder, error))?;
        }
        fs::copy(source, target).map_err(|error| Error::file("copy", source, error))?;
        copied += 1;
        bytes += info.len();
    }
    Ok((copied, left_out))
}
