//! Committing chosen files without touching what else is staged.

use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Error, Result, hash};
use fl_proto_services::git::{GitCommit, GitFile, GitOperation};

use super::exec::chomp;
use super::{Binary, LineSink, RunOptions, git_error, git_operation, must_git, run};

const PATHSPEC: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];
const TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// What to commit and how.
pub struct CommitInput<'a> {
    pub cwd: &'a Path,
    /// Every changed file.
    pub files: &'a [GitFile],
    /// The chosen ones; all when absent.
    pub paths: Option<&'a [String]>,
    pub message: &'a str,
    pub signal: Abort,
    pub on_line: Option<LineSink>,
}

/// The changed files the chosen paths name.
pub fn selected_files(files: &[GitFile], paths: Option<&[String]>) -> Result<Vec<GitFile>> {
    let Some(paths) = paths else {
        return Ok(files.to_vec());
    };
    let changes: HashMap<&str, &GitFile> = files
        .iter()
        .map(|file| (file.path.as_str(), file))
        .collect();
    let mut seen = HashSet::new();
    paths
        .iter()
        .filter(|path| seen.insert(path.as_str()))
        .map(|path| {
            changes
                .get(path.as_str())
                .map(|file| (*file).clone())
                .ok_or_else(|| {
                    let path = redact(path);
                    Error::invalid(format!(
                        "{path} no longer has changes. Refresh and try again."
                    ))
                })
        })
        .collect()
}

fn paths_of(files: &[GitFile]) -> Vec<&str> {
    let mut seen = HashSet::new();
    files
        .iter()
        .flat_map(|file| [Some(&file.path), file.original.as_ref()])
        .flatten()
        .map(String::as_str)
        .filter(|path| seen.insert(*path))
        .collect()
}

fn pathspec(paths: &[&str]) -> Vec<u8> {
    paths
        .iter()
        .flat_map(|path| path.bytes().chain([0]))
        .collect()
}

/// For lists of files: a cut one would leave files of a large repository out of the commit, and
/// its lines are no progress to show.
fn listing(options: &RunOptions) -> RunOptions {
    RunOptions {
        max_bytes: usize::MAX,
        on_line: None,
        ..options.clone()
    }
}

async fn indexed(cwd: &Path, options: &RunOptions) -> Result<HashSet<String>> {
    let args = ["ls-files", "--cached", "-z"];
    let output = must_git(cwd, &args, &listing(options)).await?;
    Ok(output.split_terminator('\0').map(str::to_owned).collect())
}

/// Puts the files into the index as they are on disk, deletions included.
pub fn stage_files<'a>(
    cwd: &'a Path,
    files: &'a [GitFile],
    options: &'a RunOptions,
) -> BoxFuture<'a, Result<()>> {
    Box::pin(async move {
        if files.is_empty() {
            return Ok(());
        }
        // Git add rejects a missing path that was already removed from the index.
        let indexed = indexed(cwd, options).await?;
        let mut present = Vec::new();
        for path in paths_of(files) {
            let there = indexed.contains(path)
                || match cwd.join(path).symlink_metadata() {
                    Ok(_) => true,
                    Err(error) => match error.kind() {
                        ErrorKind::NotFound | ErrorKind::NotADirectory => false,
                        _ => return Err(Error::file("read", &cwd.join(path), error)),
                    },
                };
            if there {
                present.push(path);
            }
        }
        if present.is_empty() {
            return Ok(());
        }
        let args = ["--literal-pathspecs", "add", "-A", PATHSPEC[0], PATHSPEC[1]];
        let options = RunOptions {
            input: Some(pathspec(&present)),
            ..options.clone()
        };
        must_git(cwd, &args, &options).await?;
        Ok(())
    })
}

/// The paths git knows after staging: in the index, or deleted from it. A file that was added and
/// then removed is neither, and a file that became a folder is deleted by the files in that folder;
/// naming either would fail the whole commit.
async fn committable<'a>(
    cwd: &Path,
    files: &'a [GitFile],
    options: &RunOptions,
) -> Result<Vec<&'a str>> {
    let mut known = indexed(cwd, options).await?;
    let args = [
        "diff",
        "--cached",
        "--no-renames",
        "--name-only",
        "--diff-filter=D",
        "-z",
        "HEAD",
    ];
    // Fails before the first commit, when nothing can be deleted.
    let deleted = run(Binary::Git, cwd, &args, &listing(options)).await;
    let paths = paths_of(files);
    if deleted.ok {
        let became_folder = |gone: &&str| {
            let info = cwd.join(gone).symlink_metadata();
            let mut inside = paths.iter().filter_map(|path| path.strip_prefix(gone));
            info.is_ok_and(|info| info.is_dir()) && inside.any(|rest| rest.starts_with('/'))
        };
        let deleted = deleted.stdout.split_terminator('\0');
        known.extend(
            deleted
                .filter(|path| !became_folder(path))
                .map(str::to_owned),
        );
    }
    // Status names a repository inside this one with a slash at the end, the index without. A name
    // that is not UTF-8 was not read right: git refuses it, so that no chosen file is left out
    // unnoticed.
    let names = |path: &&str| {
        known.contains(path.trim_end_matches('/')) || path.contains(char::REPLACEMENT_CHARACTER)
    };
    Ok(paths.iter().copied().filter(names).collect())
}

async fn head(cwd: &Path) -> Option<String> {
    let args = ["rev-parse", "--verify", "--quiet", "HEAD"];
    let result = run(Binary::Git, cwd, &args, &RunOptions::default()).await;
    result.ok.then_some(result.stdout)
}

/// A folder beside the index that is removed when it goes out of use.
struct Work(PathBuf);

impl Work {
    fn beside(index: &Path) -> Result<Self> {
        let name = format!("flecten-commit-{}", hash::hex(&hash::random_bytes::<6>()));
        let folder = index.parent().unwrap_or(index).join(name);
        std::fs::create_dir(&folder).map_err(|error| Error::file("create", &folder, error))?;
        Ok(Self(folder))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_private(path: &Path, text: &str) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|error| Error::file("write", path, error))
}

async fn commit(
    input: &CommitInput<'_>,
    files: &[GitFile],
    message_file: &Path,
    whole_index: bool,
    options: &RunOptions,
) -> Result<()> {
    let mut options = RunOptions {
        on_line: input.on_line.clone(),
        ..options.clone()
    };
    stage_files(input.cwd, files, &options).await?;
    let file = format!("--file={}", message_file.display());
    let mut args = vec!["--literal-pathspecs", "commit", &file];
    if !whole_index {
        let paths = committable(input.cwd, files, &options).await?;
        if paths.is_empty() {
            return Err(Error::invalid("There are no changes to commit."));
        }
        args.extend(["--only", PATHSPEC[0], PATHSPEC[1]]);
        options.input = Some(pathspec(&paths));
    }
    let mut result = run(Binary::Git, input.cwd, &args, &options).await;
    if result.ok {
        return Ok(());
    }
    if result.stderr.is_empty() {
        result.stderr = std::mem::take(&mut result.stdout);
    }
    Err(git_error(&result))
}

/// Commits the chosen files. A commit that fails leaves the index as it was.
pub fn commit_files(input: CommitInput<'_>) -> BoxFuture<'_, Result<GitCommit>> {
    Box::pin(async move {
        let files = selected_files(input.files, input.paths)?;
        let options = RunOptions::with_signal(&input.signal).timeout(TIMEOUT);
        let args = ["rev-parse", "--path-format=absolute", "--git-path", "index"];
        let index = PathBuf::from(chomp(&must_git(input.cwd, &args, &options).await?));
        let work = Work::beside(&index)?;
        let backup = work.0.join("index");
        let message_file = work.0.join("message");
        let saved = match std::fs::copy(&index, &backup) {
            Ok(_) => true,
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            Err(error) => return Err(Error::file("copy", &index, error)),
        };
        write_private(&message_file, input.message)?;
        let args = ["rev-parse", "--absolute-git-dir"];
        let git_dir = must_git(input.cwd, &args, &options).await?;
        let whole_index = matches!(
            git_operation(Path::new(chomp(&git_dir))),
            Some(GitOperation::Merge | GitOperation::CherryPick | GitOperation::Revert)
        );
        if !whole_index && files.is_empty() {
            return Err(Error::invalid("There are no changes to commit."));
        }
        let before = head(input.cwd).await;
        let committed = commit(&input, &files, &message_file, whole_index, &options).await;
        // A hook that runs after the commit can fail or hang once HEAD has already moved. The
        // commit is there then, and the old index would show it as staged reverts.
        if let Err(error) = committed
            && head(input.cwd).await == before
        {
            let restored = match saved {
                true => std::fs::rename(&backup, &index),
                false => match std::fs::remove_file(&index) {
                    Err(gone) if gone.kind() == ErrorKind::NotFound => Ok(()),
                    other => other,
                },
            };
            restored.map_err(|failure| Error::file("restore", &index, failure))?;
            return Err(error);
        }
        let args = ["log", "-1", "--format=%H%n%s", "HEAD"];
        let output = must_git(input.cwd, &args, &RunOptions::default()).await?;
        let mut lines = output.split('\n');
        Ok(GitCommit {
            sha: lines.next().unwrap_or_default().to_owned(),
            subject: lines.next().unwrap_or_default().to_owned(),
        })
    })
}
