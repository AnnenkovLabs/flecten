//! What the `github` tool reads through the `gh` program.

use std::path::PathBuf;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_git::git::{Binary, RunOptions, git_error, run};
use fl_git::github::{failed_logs, read_pull};
use fl_ports::{GitHubRepo, PullDiff, PullLogs, PullReads};
use fl_proto_services::git::PullDetail;

pub(crate) struct GitHubReads {
    pub cwd: PathBuf,
}

impl PullReads for GitHubReads {
    fn view<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>> {
        Box::pin(async move { read_pull(repo, number, &signal).await })
    }

    fn diff<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDiff>> {
        Box::pin(async move {
            let options = RunOptions::with_signal(&signal).timeout(Duration::from_secs(30));
            let (number, repo) = (number.to_string(), format!("{}/{}", repo.host, repo.repo));
            let args = ["pr", "diff", &number, "--repo", &repo];
            let answer = run(Binary::Gh, &self.cwd, &args, &options).await;
            if !answer.ok {
                return Err(git_error(&answer));
            }
            Ok(PullDiff {
                text: answer.stdout,
                truncated: answer.truncated,
            })
        })
    }

    fn failed_logs<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        check: Option<&'a str>,
        lines: usize,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullLogs>> {
        Box::pin(async move {
            let logs = failed_logs(repo, number, check, lines, &signal).await?;
            Ok(PullLogs {
                output: logs.output,
                url: logs.url,
            })
        })
    }
}
