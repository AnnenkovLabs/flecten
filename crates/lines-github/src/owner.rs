//! Which line answers for which repository.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;

use fl_base::Result;
use fl_base::git::{GitCall, git_base_environment, run_git};
use fl_lines::{Line, LinesRuntime};
use indexmap::IndexMap;
use reqwest::Url;

use crate::lock;

/// `owner/repo` of a GitHub remote URL (https, ssh or scp form), or nothing for any other host.
pub fn repo_of_remote(remote: &str) -> Option<String> {
    let text = remote.trim();
    let path = match text.strip_prefix("git@github.com:") {
        Some(path) => path.to_owned(),
        None => {
            let url = Url::parse(text).ok()?;
            if url.host_str() != Some("github.com") {
                return None;
            }
            url.path().trim_start_matches('/').to_owned()
        }
    };
    let path = path.strip_suffix(".git").unwrap_or(&path);
    let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [owner, name] => Some(format!("{owner}/{name}")),
        _ => None,
    }
}

/// What a quick look with git in a folder prints; nothing when it fails.
pub(crate) async fn git_value(folder: &Path, args: &[&str]) -> Option<String> {
    let call = GitCall {
        deadline: Some(tokio::time::Instant::now() + std::time::Duration::from_secs(20)),
        ..GitCall::default()
    };
    let environment = git_base_environment();
    let out = run_git(OsStr::new("git"), args, folder, &environment, call)
        .await
        .ok()?;
    (out.code == 0 && !out.timed_out).then(|| out.text().trim().to_owned())
}

pub(crate) async fn repo_of_project(path: &str) -> Option<String> {
    let remote = git_value(Path::new(path), &["remote", "get-url", "origin"]).await?;
    repo_of_remote(&remote)
}

#[derive(Clone)]
pub(crate) struct Owner {
    pub line: Arc<Line>,
    pub project: String,
}

/// The line that answers for each repository: the first, in the person's order, that has GitHub on
/// and a project whose `origin` is that repository. A line without a project list has them all.
pub(crate) async fn owners(home: &LinesRuntime) -> Result<IndexMap<String, Owner>> {
    let profile = home.options.cwd.parent().unwrap_or(&home.options.cwd);
    let mut remotes = Vec::new();
    for project in fl_base::paths::read_project_index(profile)?.projects {
        let path = project.path.to_string_lossy().into_owned();
        if let Some(repo) = repo_of_project(&path).await {
            remotes.push((path, repo));
        }
    }
    let mut found = IndexMap::new();
    for line in home.lines() {
        let (on, projects) = {
            let book = lock(&line.book);
            (book.line.github, book.line.projects.clone())
        };
        if !on {
            continue;
        }
        for (path, repo) in &remotes {
            if projects.as_ref().is_none_or(|own| own.contains(path)) {
                found.entry(repo.clone()).or_insert_with(|| Owner {
                    line: line.clone(),
                    project: path.clone(),
                });
            }
        }
    }
    Ok(found)
}
