//! A GitHub pull request attached to a message by its link.

use std::path::PathBuf;
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Error, Result, utf16};
use fl_events::context_reference::{ContextKind, ContextReference, check_context_references};
use fl_git::github::{access, rest};
use fl_proto_services::git::GitHubAccess;
use serde::Deserialize;

const HOST: &str = "github.com";
const MAX_BODY_UNITS: usize = 50_000;
const MAX_RESPONSE_BYTES: usize = 250_000;
const TIMEOUT: Duration = Duration::from_secs(15);
const TOO_LARGE: &str = "Pull request context exceeds the size limit.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestParts {
    pub owner: String,
    pub repository: String,
    pub number: u64,
}

/// Names become part of an API path, so only what GitHub allows in them passes.
fn is_name(value: &str) -> bool {
    value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

/// Reads `https://github.com/owner/repo/pull/123` and nothing else.
pub fn pull_request_parts(raw: &str) -> Result<PullRequestParts> {
    let parts = || {
        let url = url::Url::parse(raw).ok()?;
        let mut path = url.path().split('/').filter(|part| !part.is_empty());
        let (owner, repository) = (path.next()?, path.next()?);
        let (kind, id) = (path.next()?, path.next()?);
        let number = id.parse().ok().filter(|&number: &u64| number > 0)?;
        let good = url.scheme() == "https"
            && url.host_str() == Some(HOST)
            && url.username().is_empty()
            && url.password().is_none()
            && is_name(owner)
            && is_name(repository)
            && kind == "pull"
            && path.next().is_none();
        good.then(|| PullRequestParts {
            owner: owner.to_owned(),
            repository: repository.to_owned(),
            number,
        })
    };
    parts().ok_or_else(|| {
        Error::invalid("Enter a GitHub PR URL: https://github.com/owner/repo/pull/123")
    })
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

#[derive(Deserialize)]
struct Branch {
    #[serde(rename = "ref")]
    name: String,
}

#[derive(Deserialize)]
struct Answer {
    number: u64,
    title: String,
    body: Option<String>,
    state: String,
    html_url: String,
    user: Login,
    base: Branch,
    head: Branch,
}

/// The pull request as GitHub shows it to anyone.
async fn public_pull(path: &str) -> Result<serde_json::Value> {
    let failed = |error: reqwest::Error| Error::invalid(format!("GitHub request failed: {error}"));
    // The workspace builds TLS with ring only, which rustls marks as old for lacking PQ suites.
    // Another part of the program may have installed it already.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let _ = provider.install_default();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Flecten")
        .timeout(TIMEOUT)
        .build()
        .map_err(failed)?;
    let mut response = client
        .get(format!("https://api.github.com/{path}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(failed)?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err(Error::invalid(format!(
            "GitHub returned HTTP {status}. Check PR access."
        )));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(Error::invalid(TOO_LARGE));
        }
        body.extend_from_slice(&chunk);
    }
    fl_base::json::from_slice(&body).map_err(|_| unexpected())
}

fn unexpected() -> Error {
    Error::invalid("GitHub returned an unexpected response.")
}

/// Reads the pull request with `gh` when it is signed in, else without an account.
pub fn pull_request_context(
    raw: String,
    cwd: PathBuf,
    signal: Abort,
) -> BoxFuture<'static, Result<ContextReference>> {
    Box::pin(async move {
        let PullRequestParts {
            owner,
            repository,
            number,
        } = pull_request_parts(&raw)?;
        let repo = format!("{owner}/{repository}");
        let path = format!("repos/{repo}/pulls/{number}");
        let signed_in = access(Some(HOST), Some(&cwd), true, &signal).await? == GitHubAccess::Ready;
        let value = if signed_in {
            rest(&cwd, HOST, "GET", &path, None, &signal).await?
        } else {
            fl_base::abortable(Box::pin(public_pull(&path)), &signal).await?
        };
        let pull: Answer = fl_base::json::from_value(value).map_err(|_| unexpected())?;
        let body = pull.body.unwrap_or_default();
        let text = format!(
            "Author: {}\nState: {}\nBase: {}\nHead: {}\n\n{}",
            pull.user.login,
            pull.state,
            pull.base.name,
            pull.head.name,
            utf16::head(&body, MAX_BODY_UNITS),
        );
        let reference = ContextReference {
            kind: ContextKind::PullRequest,
            source: redact(&pull.html_url).into_owned(),
            label: redact(&format!("{repo} #{}: {}", pull.number, pull.title)).into_owned(),
            text: redact(&text).into_owned(),
        };
        check_context_references(std::slice::from_ref(&reference), "pullRequest")
            .map_err(|issue| Error::invalid(format!("{issue}")))?;
        Ok(reference)
    })
}
