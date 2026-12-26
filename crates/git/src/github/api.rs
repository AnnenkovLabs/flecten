//! One request through `gh api`, and what GitHub says when it fails.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Abort, BoxFuture, Result, json, utf16};
use fl_ports::GitHubRepo;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub(super) use super::failure::{FailureKind, failure, parse, unexpected};
use super::failure::{graph_errors, kind_of, refusal};
use crate::git::{Binary, LineSink, RunOptions, run};

const LOG_LINE: usize = 40_000;

struct Response<'a> {
    status: u16,
    /// Names in lower case.
    headers: Vec<(String, &'a str)>,
    body: &'a str,
}

/// Splits the output of `gh api --include` into status, headers and body.
fn response(output: &str) -> Response<'_> {
    let plain = Response {
        status: 0,
        headers: Vec::new(),
        body: output,
    };
    let Some((first, mut rest)) = output.split_once('\n') else {
        return plain;
    };
    if !first.starts_with("HTTP/") {
        return plain;
    }
    let status = first
        .split(' ')
        .nth(1)
        .and_then(|code| code.trim().parse().ok())
        .unwrap_or(0);
    let mut headers = Vec::new();
    while let Some((line, after)) = rest.split_once('\n') {
        rest = after;
        let line = line.trim_end();
        if line.is_empty() {
            return Response {
                status,
                headers,
                body: rest,
            };
        }
        if let Some((name, value)) = line.split_once(':').filter(|(name, _)| !name.is_empty()) {
            headers.push((name.to_ascii_lowercase(), value.trim()));
        }
    }
    Response {
        status,
        headers,
        body: "",
    }
}

pub(super) struct Answer {
    /// Null when the body is empty or not JSON.
    pub raw: Value,
    pub body: String,
    /// Lines of the status and headers, as a line sink saw them.
    header_lines: usize,
    truncated: bool,
}

pub(super) async fn request(
    cwd: &Path,
    args: &[&str],
    input: Option<&Value>,
    signal: &Abort,
    on_line: Option<LineSink>,
) -> Result<Answer> {
    let args: Vec<&str> = args
        .iter()
        .copied()
        .chain(["--include", "--input", "-"])
        .collect();
    let streams = on_line.is_some();
    let options = RunOptions {
        input: input.map(|value| value.to_string().into_bytes()),
        on_line,
        ..RunOptions::with_signal(signal)
    };
    let result = run(Binary::Gh, cwd, &args, &options).await;
    signal.check()?;
    let Response {
        status,
        headers,
        body,
    } = response(&result.stdout);
    let raw = json::parse(body).unwrap_or(Value::Null);
    if !result.ok || status >= 400 {
        let fallback = [result.stderr.as_str(), body, "GitHub request failed."]
            .into_iter()
            .find(|text| !text.is_empty())
            .unwrap_or_default();
        let (types, message) = refusal(&raw, status, fallback);
        let types: Vec<&str> = types.iter().map(String::as_str).collect();
        return Err(failure(kind_of(status, &headers, &types), &message));
    }
    if result.truncated && !streams {
        return Err(failure(
            FailureKind::Invalid,
            "GitHub response exceeds the size limit.",
        ));
    }
    Ok(Answer {
        raw,
        body: body.to_owned(),
        header_lines: if status == 0 { 0 } else { headers.len() + 1 },
        truncated: result.truncated,
    })
}

/// The data of a GraphQL query.
pub(super) async fn graphql<T: DeserializeOwned>(
    cwd: &Path,
    host: &str,
    query: &str,
    variables: Value,
    signal: &Abort,
) -> Result<T> {
    let input = serde_json::json!({ "query": query, "variables": variables });
    let args = ["api", "graphql", "--hostname", host];
    let mut answer = request(cwd, &args, Some(&input), signal, None).await?;
    if !answer.raw.is_object() {
        return Err(unexpected());
    }
    let errors = graph_errors(&answer.raw);
    if !errors.is_empty() {
        let (types, messages): (Vec<_>, Vec<_>) = errors.into_iter().unzip();
        let types: Vec<&str> = types.iter().map(String::as_str).collect();
        return Err(failure(kind_of(200, &[], &types), &messages.join("\n")));
    }
    parse(answer.raw["data"].take())
}

/// A REST request; null when GitHub answers with no body.
pub fn rest<'a>(
    cwd: &'a Path,
    host: &'a str,
    method: &'a str,
    path: &'a str,
    body: Option<&'a Value>,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<Value>> {
    Box::pin(async move {
        let args = ["api", "--hostname", host, "--method", method, path];
        let answer = request(cwd, &args, body, signal, None).await?;
        if answer.raw.is_null() && !answer.body.is_empty() && answer.body.trim() != "null" {
            return Err(unexpected());
        }
        Ok(answer.raw)
    })
}

/// The body of a GET. With `tail` above zero an answer too large to keep gives its last lines.
pub fn rest_text<'a>(
    repo: &'a GitHubRepo,
    path: &'a str,
    signal: &'a Abort,
    tail: usize,
) -> BoxFuture<'a, Result<String>> {
    Box::pin(async move {
        let lines = Arc::new(Mutex::new((0_usize, VecDeque::new())));
        let kept = Arc::clone(&lines);
        let sink: LineSink = Arc::new(move |line: String| {
            let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
            kept.0 += 1;
            let number = kept.0;
            kept.1
                .push_back((number, utf16::tail(&line, LOG_LINE).to_owned()));
            if kept.1.len() > tail {
                kept.1.pop_front();
            }
        });
        let args = ["api", "--hostname", &repo.host, "--method", "GET", path];
        let on_line = (tail > 0).then_some(sink);
        let answer = request(&repo.cwd, &args, None, signal, on_line).await?;
        if !answer.truncated {
            return Ok(answer.body);
        }
        let lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
        let body = lines
            .1
            .iter()
            .filter(|(number, _)| *number > answer.header_lines);
        Ok(body
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join("\n"))
    })
}

#[cfg(test)]
mod tests {
    use super::{FailureKind, kind_of, response};

    #[test]
    fn reads_status_headers_and_body() {
        let answer = response("HTTP/2.0 403 Forbidden\r\nRetry-After: 5\r\n\r\n{\"a\":1}");
        assert_eq!(answer.status, 403);
        assert_eq!(answer.body, "{\"a\":1}");
        assert_eq!(
            kind_of(answer.status, &answer.headers, &[]),
            FailureKind::Rate
        );
        assert_eq!(response("plain").status, 0);
        assert_eq!(kind_of(403, &[], &[]), FailureKind::Forbidden);
        assert_eq!(kind_of(200, &[], &["RATE_LIMITED"]), FailureKind::Rate);
    }
}
