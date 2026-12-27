//! Commit messages, pull request texts and branch names.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use fl_base::fs::read_start;
use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Error, Result, hash, paths, prompt, strings, utf16};
use fl_proto_services::git::GitFile;

use super::{Binary, RunOptions, must_git, run, selected_files, stage_files};

/// Asks the model: system prompt, content, signal.
pub type Generate =
    Arc<dyn Fn(String, String, Abort) -> BoxFuture<'static, Result<String>> + Send + Sync>;

const STAT_LIMIT: usize = 6000;
const DIFF_LIMIT: usize = 40_000;
const TEMPLATES: [&str; 6] = [
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "pull_request_template.md",
    "PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
    "docs/PULL_REQUEST_TEMPLATE.md",
];

/// A commit message, and whether the model wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub message: String,
    pub written: bool,
}

/// Title and body of a pull request, and whether the model wrote them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullText {
    pub title: String,
    pub body: String,
    pub written: bool,
}

/// Title and body of a reply, without a code fence around the whole of it.
fn split_reply(reply: &str) -> Result<(String, String)> {
    let mut lines: Vec<&str> = strings::trim(reply).split('\n').collect();
    let first = lines.first().copied().unwrap_or_default();
    let fence = &first[..first.len() - first.trim_start_matches('`').len()];
    if fence.len() >= 3
        && lines
            .last()
            .is_some_and(|line| strings::trim(line) == fence)
    {
        lines.pop();
        if !lines.is_empty() {
            lines.remove(0);
        }
    }
    let compact = lines.join("\n");
    let compact = strings::trim(&compact);
    let (title, body) = compact.split_once('\n').unwrap_or((compact, ""));
    let title = strings::trim(title);
    if title.is_empty() {
        return Err(Error::invalid("The model answered with no text."));
    }
    Ok((title.to_owned(), strings::trim(body).to_owned()))
}

fn head(text: &str, limit: usize) -> String {
    utf16::head(&redact(text), limit).trim_end().to_owned()
}

fn diff_section(diff: &str) -> String {
    let text = head(diff, DIFF_LIMIT);
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("# Diff\n\n{fence}diff\n{text}\n{fence}")
}

async fn patch(cwd: &Path, range: &str, options: &RunOptions) -> Result<(String, String)> {
    let flags = [
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--find-renames",
    ];
    let stat: Vec<&str> = flags.into_iter().chain(["--stat", range, "--"]).collect();
    let diff: Vec<&str> = flags.into_iter().chain([range, "--"]).collect();
    tokio::try_join!(must_git(cwd, &stat, options), must_git(cwd, &diff, options))
}

/// A private index, so that the message describes exactly the chosen files.
async fn ask_commit(
    cwd: &Path,
    branch: Option<&str>,
    files: &[GitFile],
    generate: &Generate,
    signal: &Abort,
) -> Result<String> {
    let name = format!("flecten-message-{}", hash::hex(&hash::random_bytes::<6>()));
    let work = paths::temp_dir().join(name);
    std::fs::create_dir(&work).map_err(|error| Error::file("create", &work, error))?;
    let content = async {
        let mut options = RunOptions::with_signal(signal);
        let plain = options.clone();
        options.env = vec![("GIT_INDEX_FILE".into(), work.join("index").into())];
        let log = ["log", "-10", "--format=%s", "HEAD"];
        let recent = run(Binary::Git, cwd, &log, &plain).await;
        let tree = if recent.ok { "HEAD" } else { "--empty" };
        must_git(cwd, &["read-tree", tree], &options).await?;
        stage_files(cwd, files, &options).await?;
        let (stat, diff) = patch(cwd, "--cached", &options).await?;
        let content = [
            format!("# Branch\n\n{}", redact(branch.unwrap_or("Detached HEAD"))),
            format!("# Recent commits\n\n{}", redact(&recent.stdout).trim_end()),
            format!("# Changed files\n\n{}", head(&stat, STAT_LIMIT)),
            diff_section(&diff),
        ];
        Ok::<_, Error>(content.join("\n\n"))
    }
    .await;
    let _ = std::fs::remove_dir_all(&work);
    let system = prompt!("commit-message.md").into_owned();
    let reply = generate(system, content?, signal.clone()).await?;
    let (title, body) = split_reply(&reply)?;
    let title = utf16::head(&title, 72).trim_end();
    Ok(if body.is_empty() {
        title.to_owned()
    } else {
        format!("{title}\n\n{body}")
    })
}

/// The message of a commit of `files`; from the file list when the model does not answer.
pub fn commit_message<'a>(
    cwd: &'a Path,
    branch: Option<&'a str>,
    files: &'a [GitFile],
    chosen: Option<&'a [String]>,
    generate: &'a Generate,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<Written>> {
    Box::pin(async move {
        let files = selected_files(files, chosen)?;
        signal.check()?;
        match ask_commit(cwd, branch, &files, generate, signal).await {
            Ok(message) => Ok(Written {
                message,
                written: true,
            }),
            Err(_) => {
                signal.check()?;
                let message = match files.as_slice() {
                    [file] => {
                        let name = file.path.rsplit('/').next().unwrap_or(&file.path);
                        format!("Update {}", redact(name))
                    }
                    _ => format!("Update {} files", files.len()),
                };
                Ok(Written {
                    message,
                    written: false,
                })
            }
        }
    })
}

/// The template of the repository. A link that leads out of it would send other files to the model.
fn pull_template(cwd: &Path) -> Option<String> {
    let root = paths::canonical_existing_path(cwd).ok()?;
    let inside = |path: &&str| {
        let found = paths::canonical_existing_path(&cwd.join(path)).ok()?;
        found.starts_with(&root).then_some(found)
    };
    let (bytes, _) = TEMPLATES
        .iter()
        .filter_map(inside)
        .find_map(|path| read_start(&path, 32_000).ok())?;
    let text = strings::lossy(bytes);
    Some(utf16::head(&redact(&text), 8000).to_owned())
}

/// Title and body for the commits since `base_ref`; from their subjects when the model is silent.
pub fn pull_text<'a>(
    cwd: &'a Path,
    base: &'a str,
    branch: &'a str,
    base_ref: &'a str,
    generate: &'a Generate,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<PullText>> {
    Box::pin(async move {
        let options = RunOptions::with_signal(signal);
        let range = format!("{base_ref}...HEAD");
        let since = format!("{base_ref}..HEAD");
        let subject_args = ["log", "--format=%s", &since, "--"];
        let commits = run(Binary::Git, cwd, &subject_args, &options).await;
        let asked = async {
            let body_args = ["log", "--format=%B", &since, "--"];
            let ((stat, diff), log) = tokio::try_join!(
                patch(cwd, &range, &options),
                must_git(cwd, &body_args, &options),
            )?;
            let mut content = vec![
                format!(
                    "# Base and head\n\nBase: {}\nHead: {}",
                    redact(base),
                    redact(branch)
                ),
                format!("# Commits\n\n{}", head(&log, 12_000)),
                format!("# Changed files\n\n{}", head(&stat, STAT_LIMIT)),
                diff_section(&diff),
            ];
            let template = pull_template(cwd);
            content.extend(template.map(|text| format!("# Pull request template\n\n{text}")));
            let system = prompt!("pull-request-text.md").into_owned();
            split_reply(&generate(system, content.join("\n\n"), signal.clone()).await?)
        };
        match asked.await {
            Ok((title, body)) => Ok(PullText {
                title,
                body,
                written: true,
            }),
            Err(_) => {
                signal.check()?;
                let subjects = redact(&commits.stdout);
                let subjects: Vec<&str> = subjects
                    .trim_end()
                    .split('\n')
                    .filter(|line| !line.is_empty())
                    .collect();
                let title = match subjects.as_slice() {
                    [only] => (*only).to_owned(),
                    _ => redact(branch).into_owned(),
                };
                let body = subjects
                    .iter()
                    .map(|line| format!("- {line}"))
                    .collect::<Vec<_>>();
                Ok(PullText {
                    title,
                    body: body.join("\n"),
                    written: false,
                })
            }
        }
    })
}

/// A branch of the harness named after the first line of a message, not one of `existing`.
pub fn branch_name(message: &str, existing: &HashSet<String>) -> String {
    let subject = message
        .split('\n')
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let mut slug = strings::dash_slug(&subject);
    slug.truncate(48);
    if slug.ends_with('-') {
        slug.pop();
    }
    if slug.len() < 3 {
        slug = format!("change-{}", hash::hex(&hash::random_bytes::<3>()));
    }
    let base = format!("flecten/{slug}");
    let mut name = base.clone();
    let mut suffix = 1;
    while existing.contains(&name) {
        suffix += 1;
        name = format!("{base}-{suffix}");
    }
    name
}
