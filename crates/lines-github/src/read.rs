//! Read-only views of GitHub for the model. Everything in them was written by other people.

use fl_base::{Error, Result, strings, utf16};

use crate::args::{Args, Operation, need};
use crate::http::Call;
use crate::hub::Hub;
use crate::moves::last_lines;
use crate::schemas::{CheckRuns, Comment, Issue, Pull, PullFile, Review, Search, who};
use crate::wake::fence;

const DIFF_LIMIT: usize = 200_000;

fn joined(rows: Vec<String>, empty: &str) -> String {
    match rows.is_empty() {
        true => empty.to_owned(),
        false => rows.join("\n"),
    }
}

/// Whether the address of a search result lies in `repo`.
fn within(url: &str, repo: &str) -> bool {
    let path = url.split('/').skip(3).collect::<Vec<_>>().join("/");
    let prefix = format!("{}/", repo.to_lowercase());
    path.to_lowercase().starts_with(&prefix)
}

impl Hub {
    async fn text(&self, repo: &str, path: &str, accept: Option<&str>) -> Result<String> {
        let call = Call {
            accept,
            ..Call::default()
        };
        Ok(self.request("GET", repo, path, call).await?.text)
    }

    async fn search(&self, repo: &str, query: &str) -> Result<String> {
        let q = strings::encode_uri_component(&format!("{query} repo:{repo}"));
        let path = format!("/search/issues?q={q}&per_page=20");
        let found = self.get::<Search>(repo, &path).await?;
        let rows = found
            .map_or_else(Vec::new, |f| f.items)
            .into_iter()
            // A `repo:` of the query's own would reach other repositories of the installation.
            .filter(|i| within(&i.html_url, repo))
            .map(|i| {
                let pull = if i.pull_request.is_some() {
                    ", pull request"
                } else {
                    ""
                };
                format!(
                    "#{} {} ({}{pull}, {}) {}",
                    i.number,
                    i.title,
                    i.state,
                    who(&i.user),
                    i.html_url
                )
            })
            .collect();
        Ok(joined(rows, "Nothing found."))
    }

    async fn issue_view(&self, repo: &str, n: i64) -> Result<String> {
        let path = format!("/repos/{repo}/issues/{n}");
        let issue = self.get::<Issue>(repo, &path).await?;
        let path = format!("/repos/{repo}/issues/{n}/comments?per_page=100");
        let comments: Vec<Comment> = self.list(repo, &path).await?;
        let issue = issue.ok_or_else(|| Error::invalid(format!("There is no issue #{n}.")))?;
        let labels: Vec<_> = issue.labels.iter().map(|l| l.name.clone()).collect();
        let labels = match labels.is_empty() {
            true => "none".to_owned(),
            false => labels.join(", "),
        };
        let mut parts = vec![
            format!(
                "#{n} {} ({}, {}; labels: {labels})",
                issue.title,
                issue.state,
                who(&issue.user)
            ),
            fence(&issue.body),
        ];
        parts.extend(
            comments
                .iter()
                .map(|c| format!("Comment {} by {}:\n{}", c.id, who(&c.user), fence(&c.body))),
        );
        Ok(parts.join("\n\n"))
    }

    async fn pull_view(&self, repo: &str, n: i64, chat: &str) -> Result<String> {
        let path = format!("/repos/{repo}/pulls/{n}");
        let Some(pull) = self.get::<Pull>(repo, &path).await? else {
            return Ok("Not found.".to_owned());
        };
        self.saw_head(chat, repo, n, &pull.head.sha);
        let path = format!("/repos/{repo}/pulls/{n}/reviews?per_page=100");
        let reviews: Vec<Review> = self.list(repo, &path).await?;
        let path = format!("/repos/{repo}/pulls/{n}/comments?per_page=100");
        let inline: Vec<Comment> = self.list(repo, &path).await?;
        let path = format!("/repos/{repo}/pulls/{n}/files?per_page=100");
        let files: Vec<PullFile> = self.list(repo, &path).await?;
        let path = format!(
            "/repos/{repo}/commits/{}/check-runs?per_page=100",
            pull.head.sha
        );
        let checks = self.get::<CheckRuns>(repo, &path).await?;
        let draft = if pull.draft == Some(true) {
            ", draft"
        } else {
            ""
        };
        let origin = match pull.head.in_repo(repo) {
            true => "same repository",
            false => "from a fork",
        };
        let names: Vec<_> = files.iter().map(|f| f.filename.as_str()).collect();
        let mut parts = vec![
            format!(
                "#{n} {} ({}{draft}, {}; {} <- {}, {origin}; mergeable: {})",
                pull.title,
                pull.state,
                who(&pull.user),
                pull.base.name,
                pull.head.name,
                pull.mergeable_state.as_deref().unwrap_or("unknown")
            ),
            fence(&pull.body),
            format!("Files: {}", names.join(", ")),
        ];
        parts.extend(reviews.iter().map(|r| {
            format!(
                "Review by {} ({}):\n{}",
                who(&r.user),
                r.state,
                fence(&r.body)
            )
        }));
        parts.extend(inline.iter().map(|c| {
            format!(
                "Review comment {} by {}:\n{}",
                c.id,
                who(&c.user),
                fence(&c.body)
            )
        }));
        let rows: Vec<_> = checks
            .map_or_else(Vec::new, |c| c.check_runs)
            .iter()
            .map(|c| format!("- {}: {} (job {})", c.name, c.result(), c.id))
            .collect();
        parts.push(format!("Checks:\n{}", rows.join("\n")));
        Ok(parts.join("\n\n"))
    }

    pub(crate) async fn read(&self, repo: &str, a: &Args, chat: &str) -> Result<String> {
        match a.operation {
            Operation::Search => self.search(repo, need(a.query.as_deref(), "query")?).await,
            Operation::Issue => self.issue_view(repo, need(a.number, "number")?).await,
            Operation::Pull => self.pull_view(repo, need(a.number, "number")?, chat).await,
            Operation::Diff => {
                let number = need(a.number, "number")?;
                let path = format!("/repos/{repo}/pulls/{number}");
                // Before the diff: a push between the two leaves the older head.
                if let Some(pull) = self.get::<Pull>(repo, &path).await? {
                    self.saw_head(chat, repo, number, &pull.head.sha);
                }
                let accept = Some("application/vnd.github.diff");
                let diff = self.text(repo, &path, accept).await?;
                let total = utf16::len(&diff);
                Ok(match total > DIFF_LIMIT {
                    true => format!(
                        "{}\n[Cut at {DIFF_LIMIT} characters; the full diff is {total}.]",
                        utf16::head(&diff, DIFF_LIMIT)
                    ),
                    false => diff,
                })
            }
            Operation::Checks => {
                let name = strings::encode_uri_component(need(a.reference.as_deref(), "ref")?);
                let path = format!("/repos/{repo}/commits/{name}/check-runs?per_page=100");
                let checks = self.get::<CheckRuns>(repo, &path).await?;
                let rows = checks
                    .map_or_else(Vec::new, |c| c.check_runs)
                    .iter()
                    .map(|c| {
                        let title = c.output.as_ref().map_or("", |o| o.title.as_str());
                        format!("- {}: {} (job {}) {title}", c.name, c.result(), c.id)
                    })
                    .collect();
                Ok(joined(rows, "No checks."))
            }
            Operation::Log => {
                let job = need(a.job, "job")?;
                let path = format!("/repos/{repo}/actions/jobs/{job}/logs");
                let log = self.text(repo, &path, None).await?;
                Ok(fence(&last_lines(&log, 400)))
            }
            _ => Err(Error::invalid("Unknown operation.")),
        }
    }
}
