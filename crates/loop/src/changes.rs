//! The changes of the workspace as a diff, for the critic.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use fl_base::git::{GitCall, GitEnvironment, GitOutput, run_git};
use fl_base::strings::trim;
use fl_base::{Abort, abortable, paths, utf16};
use tokio::time::Instant;

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_DIFF: usize = 16_000;
/// Bytes read from git; far more than the critic sees, so that the counts are right.
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const FORMAT: [&str; 4] = [
    "--unified=3",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
];

#[derive(Default)]
pub(crate) struct WorkspaceDiff {
    /// Empty when nothing changed or the folder is in no repository.
    pub text: String,
    pub files: usize,
    pub lines: usize,
}

struct Repository<'a> {
    git: OsString,
    environment: GitEnvironment,
    cwd: &'a Path,
    deadline: Instant,
}

impl Repository<'_> {
    async fn run(&self, args: &[&str]) -> Option<GitOutput> {
        let call = GitCall {
            deadline: Some(self.deadline),
            max_output: Some(MAX_OUTPUT),
            ..GitCall::default()
        };
        let git: &OsStr = &self.git;
        let output = run_git(git, args, self.cwd, &self.environment, call)
            .await
            .ok()?;
        (!output.timed_out).then_some(output)
    }

    /// Changes since the last commit, staged or not.
    async fn tracked(&self) -> Option<String> {
        let head = [&["diff", "HEAD"][..], &FORMAT].concat();
        if let Some(output) = self.run(&head).await.filter(|output| output.code == 0) {
            return Some(output.text());
        }
        // A repository without a commit has only its index.
        let index = [&["diff"][..], &FORMAT].concat();
        let output = self.run(&index).await.filter(|output| output.code == 0)?;
        Some(output.text())
    }

    /// The files of `changed` that git does not know yet, whole.
    async fn created(&self, changed: &[String]) -> String {
        let inside = changed.iter().filter_map(|path| {
            let path = self.cwd.join(path);
            paths::is_inside(self.cwd, &path, &[]).then(|| path.to_string_lossy().into_owned())
        });
        let inside: Vec<String> = inside.collect();
        if inside.is_empty() {
            return String::new();
        }
        let mut args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
        args.extend(inside.iter().map(String::as_str));
        let Some(listed) = self.run(&args).await.filter(|output| output.code == 0) else {
            return String::new();
        };
        let mut diff = String::new();
        for file in listed.text().split('\0').filter(|file| !file.is_empty()) {
            let args = [
                &["diff", "--no-index"][..],
                &FORMAT,
                &["--", "/dev/null", file],
            ]
            .concat();
            if let Some(output) = self.run(&args).await {
                diff.push_str(&output.text());
            }
        }
        diff
    }
}

/// What differs from the last commit. Of the files git does not know only those the run itself
/// `changed` belong to it.
pub(crate) async fn workspace_diff(
    cwd: &Path,
    changed: &[String],
    signal: &Abort,
) -> WorkspaceDiff {
    let Some(git) = fl_base::env::which("git") else {
        return WorkspaceDiff::default();
    };
    let variables = std::env::vars_os();
    let environment: BTreeMap<_, _> = variables
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
        .chain([("GIT_OPTIONAL_LOCKS".to_owned(), "0".into())])
        .collect();
    let repository = Repository {
        git: git.into_os_string(),
        environment,
        cwd,
        deadline: Instant::now() + TIMEOUT,
    };
    let reading = async {
        let mut diff = repository.tracked().await.unwrap_or_default();
        diff.push_str(&repository.created(changed).await);
        Ok(diff)
    };
    match abortable(Box::pin(reading), signal).await {
        Ok(diff) if !trim(&diff).is_empty() => measured(diff),
        _ => WorkspaceDiff::default(),
    }
}

fn measured(diff: String) -> WorkspaceDiff {
    let (mut files, mut lines) = (0, 0);
    for line in diff.split('\n') {
        let is = |mark: &str, header: &str| line.starts_with(mark) && !line.starts_with(header);
        if line.starts_with("diff --git ") {
            files += 1;
        } else if is("+", "+++") || is("-", "---") {
            lines += 1;
        }
    }
    let text = if utf16::len(&diff) > MAX_DIFF {
        let head = utf16::head(&diff, MAX_DIFF);
        format!("{head}\n[diff truncated at {MAX_DIFF} chars]")
    } else {
        diff
    };
    WorkspaceDiff { text, files, lines }
}
