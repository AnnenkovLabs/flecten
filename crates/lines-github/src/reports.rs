//! Releases, workflow runs, branch rules, labels, files and open pull requests.

use fl_base::{Result, strings, utf16};
use serde::Deserialize;

use crate::hub::Hub;
use crate::wake::fence;

pub(crate) fn short(sha: &str) -> &str {
    utf16::head(sha, 10)
}

pub(crate) fn or(rows: Vec<String>, empty: &str) -> String {
    match rows.is_empty() {
        true => empty.to_owned(),
        false => rows.join("\n"),
    }
}

fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or_default()
}

#[derive(Deserialize)]
pub(crate) struct Release {
    pub id: i64,
    pub tag_name: String,
    pub name: Option<String>,
    pub draft: bool,
    pub prerelease: bool,
    pub published_at: Option<String>,
    pub html_url: String,
}

#[derive(Deserialize)]
struct Message {
    message: String,
}

#[derive(Deserialize)]
struct Compared {
    sha: String,
    commit: Message,
}

#[derive(Deserialize)]
struct Compare {
    total_commits: i64,
    commits: Vec<Compared>,
}

#[derive(Deserialize)]
struct Step {
    name: String,
    conclusion: Option<String>,
}

#[derive(Deserialize)]
struct Job {
    id: i64,
    name: String,
    status: String,
    conclusion: Option<String>,
    #[serde(default)]
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

#[derive(Deserialize)]
struct Run {
    id: i64,
    name: Option<String>,
    status: String,
    conclusion: Option<String>,
    head_sha: String,
    event: String,
    run_attempt: Option<i64>,
    created_at: String,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}

impl Hub {
    /// The latest release, drafts, and what has been merged since.
    pub(crate) async fn release(&self, repo: &str) -> Result<String> {
        let path = format!("/repos/{repo}/releases?per_page=10");
        let list: Vec<Release> = self.list(repo, &path).await?;
        let path = format!("/repos/{repo}/releases/latest");
        let latest = match self.get::<Release>(repo, &path).await {
            Err(error) if error.status() == Some(404) => None,
            found => found?,
        };
        let head = match &latest {
            Some(r) => format!(
                "Latest release: {} \"{}\", published {}. {}",
                r.tag_name,
                r.name.as_deref().unwrap_or_default(),
                r.published_at.as_deref().unwrap_or("null"),
                r.html_url
            ),
            None => "No release is published yet.".to_owned(),
        };
        let rows = list
            .iter()
            .map(|r| {
                let mark = match (r.draft, r.prerelease) {
                    (true, _) => " (draft)",
                    (false, true) => " (prerelease)",
                    _ => "",
                };
                let name = r.name.as_deref().unwrap_or_default();
                format!("- {}{mark} {name} {}", r.tag_name, r.html_url)
            })
            .collect();
        let mut lines = vec![head, fence(&or(rows, "No releases."))];
        if let Some(latest) = latest {
            let branch = self.default_branch(repo);
            let path = format!(
                "/repos/{repo}/compare/{}...{}?per_page=100",
                strings::encode_uri_component(&latest.tag_name),
                strings::encode_uri_component(&branch)
            );
            let since = self.get::<Compare>(repo, &path).await?;
            let total = since.as_ref().map_or(0, |s| s.total_commits);
            lines.push(format!(
                "{total} commits on {branch} since {}:",
                latest.tag_name
            ));
            let rows = since
                .map_or_else(Vec::new, |s| s.commits)
                .iter()
                .map(|c| format!("- {} {}", short(&c.sha), first_line(&c.commit.message)))
                .collect();
            lines.push(fence(&or(rows, "None.")));
        }
        Ok(lines.join("\n\n"))
    }

    /// Workflow runs of a branch, or the jobs of one run.
    pub(crate) async fn workflow(
        &self,
        repo: &str,
        branch: Option<&str>,
        run: Option<i64>,
    ) -> Result<String> {
        if let Some(run) = run {
            let path = format!("/repos/{repo}/actions/runs/{run}/jobs?per_page=100");
            let found = self.get::<Jobs>(repo, &path).await?;
            let rows = found
                .map_or_else(Vec::new, |f| f.jobs)
                .iter()
                .map(|j| {
                    let failed: Vec<_> = j
                        .steps
                        .iter()
                        .filter(|s| s.conclusion.as_deref() == Some("failure"))
                        .map(|s| s.name.as_str())
                        .collect();
                    let failed = match failed.is_empty() {
                        true => String::new(),
                        false => format!(", failed steps: {}", failed.join(", ")),
                    };
                    let result = j.conclusion.as_deref().unwrap_or(&j.status);
                    format!("- {}: {result} (job {}){failed}", j.name, j.id)
                })
                .collect();
            return Ok(or(rows, "No jobs."));
        }
        let on = branch.map_or_else(|| self.default_branch(repo), str::to_owned);
        let path = format!(
            "/repos/{repo}/actions/runs?branch={}&per_page=30",
            strings::encode_uri_component(&on)
        );
        let found = self.get::<Runs>(repo, &path).await?;
        let rows = found
            .map_or_else(Vec::new, |f| f.workflow_runs)
            .iter()
            .map(|r| {
                format!(
                    "- {}: {} (run {}, attempt {}, {}, {}, {})",
                    r.name.as_deref().unwrap_or("workflow"),
                    r.conclusion.as_deref().unwrap_or(&r.status),
                    r.id,
                    r.run_attempt.unwrap_or(1),
                    r.event,
                    short(&r.head_sha),
                    r.created_at
                )
            })
            .collect();
        Ok(format!(
            "Workflow runs on {on}, newest first:\n{}",
            or(rows, "None.")
        ))
    }
}
