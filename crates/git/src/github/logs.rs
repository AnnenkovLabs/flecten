//! The ends of the logs of failed checks.

use std::collections::{HashMap, HashSet};

use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Result, time, utf16};
use fl_ports::GitHubRepo;
use fl_proto_services::git::PullCheckState;
use serde::Deserialize;

use super::api::{FailureKind, parse, rest, rest_text};
use super::failure::failure_kind;
use super::read::read_pull_snapshot;
use super::write::{DEADLINE, check_run_ids};

const FAILED: [&str; 5] = [
    "failure",
    "timed_out",
    "cancelled",
    "startup_failure",
    "stale",
];
const OUTPUT_LIMIT: usize = 40_000;

/// The text for the agent and the pull request it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedLogs {
    pub output: String,
    pub url: String,
}

#[derive(Deserialize)]
struct Job {
    id: u64,
    check_run_url: String,
    conclusion: Option<String>,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

fn without_timestamp(line: &str) -> &str {
    match line.split_once(' ') {
        Some((stamp, rest)) if time::is_utc_datetime(stamp) => rest,
        _ => line,
    }
}

/// The failed jobs of a run, by the check run each belongs to.
async fn failed_jobs(repo: &GitHubRepo, path: &str, signal: &Abort) -> Result<HashMap<u64, u64>> {
    let mut found = HashMap::new();
    let mut page = 1;
    loop {
        let path = format!("{path}?per_page=100&page={page}");
        let response = rest(&repo.cwd, &repo.host, "GET", &path, None, signal).await?;
        let jobs: Jobs = parse(response)?;
        for job in &jobs.jobs {
            let failed = job
                .conclusion
                .as_deref()
                .is_some_and(|end| FAILED.contains(&end));
            let check = job
                .check_run_url
                .rsplit('/')
                .next()
                .and_then(|id| id.parse().ok());
            if let (true, Some(check)) = (failed, check) {
                found.insert(check, job.id);
            }
        }
        if jobs.jobs.len() < 100 {
            return Ok(found);
        }
        page += 1;
    }
}

/// The last `lines` lines of each failed check, or of the one named `check`.
pub fn failed_logs<'a>(
    repo: &'a GitHubRepo,
    number: u64,
    check: Option<&'a str>,
    lines: usize,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<FailedLogs>> {
    Box::pin(async move {
        let signal = signal.with_timeout(DEADLINE);
        let snapshot = read_pull_snapshot(repo, number, &signal).await?;
        let checks: Vec<_> = snapshot
            .detail
            .checks
            .iter()
            .filter(|entry| {
                entry.state == PullCheckState::Failed
                    && check.is_none_or(|check| entry.name == check || entry.id == check)
            })
            .collect();
        let actions: HashSet<String> = checks
            .iter()
            .filter(|entry| snapshot.workflows.contains_key(&entry.id))
            .map(|entry| entry.id.clone())
            .collect();
        let sha = &snapshot.detail.pull.head_sha;
        let ids = check_run_ids(repo, sha, &actions, &signal).await?;
        let mut jobs: HashMap<String, HashMap<u64, u64>> = HashMap::new();
        let mut output = String::new();
        for entry in checks {
            let mut log = String::new();
            if let Some(run) = snapshot.workflows.get(&entry.id) {
                let path = format!("repos/{}/actions/runs/{}/jobs", run.repo, run.id);
                if !jobs.contains_key(&path) {
                    let found = failed_jobs(repo, &path, &signal).await?;
                    jobs.insert(path.clone(), found);
                }
                let job = ids
                    .get(&entry.id)
                    .and_then(|id| jobs.get(&path).and_then(|found| found.get(id)));
                if let Some(job) = job {
                    let path = format!("repos/{}/actions/jobs/{job}/logs", run.repo);
                    match rest_text(repo, &path, &signal, lines).await {
                        Ok(raw) => {
                            let all: Vec<&str> = raw.trim_end().split('\n').collect();
                            let last = &all[all.len().saturating_sub(lines)..];
                            let last = last.iter().map(|line| without_timestamp(line));
                            log = last.collect::<Vec<_>>().join("\n");
                        }
                        Err(error) => match failure_kind(&error) {
                            Some(FailureKind::NotFound | FailureKind::Forbidden) => {}
                            _ => return Err(error),
                        },
                    }
                }
            }
            if log.is_empty() {
                let known = [&entry.description, &entry.url];
                let known: Vec<&str> = known.into_iter().flatten().map(String::as_str).collect();
                log = known.join("\n");
            }
            if log.is_empty() {
                log = "No log is available.".into();
            }
            output.push_str(&redact(&format!("## {}\n\n{log}\n\n", entry.name)));
            if utf16::len(&output) >= OUTPUT_LIMIT {
                break;
            }
        }
        let text = utf16::head(&output, OUTPUT_LIMIT).trim_end();
        let output = if text.is_empty() {
            "No failed checks."
        } else {
            text
        };
        Ok(FailedLogs {
            output: output.to_owned(),
            url: snapshot.detail.pull.url.clone(),
        })
    })
}
