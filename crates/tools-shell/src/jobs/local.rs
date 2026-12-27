//! Operations on the background commands of the session.

use std::time::Duration;

use fl_base::Result;
use fl_base::time::now_ms;
use fl_events::ToolResult;
use fl_events::job::{JobStatus, job_line, tail};
use fl_ports::{JobSnapshot, Terminals, ToolContext};
use serde_json::json;

use super::record::saved_jobs;
use super::{JobsArgs, JobsOp};
use crate::support::{failed, succeeded};

pub(crate) const NO_JOBS: &str = "No background jobs.";
const DEFAULT_LINES: usize = 80;
const MAX_OUTPUT_BYTES: usize = 50_000;

pub(super) async fn run(
    args: &JobsArgs,
    context: &ToolContext,
    terminals: &dyn Terminals,
) -> Result<ToolResult> {
    if args.op == JobsOp::List {
        return list(context, terminals).await;
    }
    let Some(id) = args.id.as_deref() else {
        return Ok(failed(format!("{} needs id", args.op.as_str())));
    };
    let Some(job) = terminals.get_job(id) else {
        return Ok(failed(format!(
            "Job {id} not found. Use op=list to see job ids."
        )));
    };
    let lines = args.lines.unwrap_or(DEFAULT_LINES);
    let mut result = match args.op {
        JobsOp::Output => output(&job.snapshot(), args.offset, lines),
        JobsOp::Stop => {
            let stopped = job.stop().await;
            terminals.settled_job(id).await;
            let view = stopped.view(now_ms());
            let text = format!("{}\n\n{}", job_line(&view), tail(&stopped.log, lines));
            succeeded(text, json!({ "kind": "jobs", "job": view }))
        }
        JobsOp::Wait => {
            let waited = tokio::select! {
                biased;
                _ = context.signal.cancelled() => {
                    return Ok(failed("Wait aborted; the job keeps running"));
                }
                waited = job.wait(args.timeout_ms.map(Duration::from_millis)) => waited,
            };
            let view = waited.job.view(now_ms());
            let passed = waited.timed_out || view.status == JobStatus::Exited;
            let state = if waited.timed_out {
                "still running after the wait"
            } else {
                "finished"
            };
            ToolResult {
                ok: passed,
                error: (!passed).then(|| {
                    let ended = || format!("Job {} {}", view.id, view.status.as_str());
                    view.error.clone().unwrap_or_else(ended)
                }),
                ..succeeded(
                    format!(
                        "{} ({state})\n\n{}",
                        job_line(&view),
                        tail(&waited.job.log, lines)
                    ),
                    json!({ "kind": "jobs", "job": view, "waitTimedOut": waited.timed_out }),
                )
            }
        }
        _ => {
            let view = job.snapshot().view(now_ms());
            succeeded(job_line(&view), json!({ "kind": "jobs", "job": view }))
        }
    };
    if job.snapshot().truncated
        && let Some(path) = job.full_output()
    {
        let path = path.to_string_lossy();
        result.output.push_str(&format!("\n\nWhole output: {path}"));
    }
    Ok(result)
}

async fn list(context: &ToolContext, terminals: &dyn Terminals) -> Result<ToolResult> {
    let now = now_ms();
    let jobs: Vec<_> = terminals
        .list_jobs()
        .iter()
        .map(|job| job.snapshot().view(now))
        .collect();
    let remote = saved_jobs(context).await?;
    let saved = remote.iter().map(|job| {
        let state = job
            .state
            .as_ref()
            .map_or("unconfirmed", |state| state.status.as_str());
        let (id, host) = (&job.id, &job.target.host);
        format!("{id} {state} at {host} (saved state; use status to reconcile)")
    });
    let lines: Vec<String> = jobs.iter().map(job_line).chain(saved).collect();
    let text = if lines.is_empty() {
        NO_JOBS.to_owned()
    } else {
        lines.join("\n")
    };
    let data = json!({ "kind": "jobs", "jobs": jobs, "remoteJobs": remote });
    Ok(succeeded(text, data))
}

/// The end of the log, or what follows `offset`. Offsets count from the start of the job, so they
/// stay right when the log drops its oldest part.
fn output(job: &JobSnapshot, offset: Option<u64>, lines: usize) -> ToolResult {
    let log = job.log.as_str();
    let view = job.view(now_ms());
    let (text, next) = match offset {
        None => (tail(log, lines), log.len()),
        Some(offset) => {
            let skipped = usize::try_from(offset.saturating_sub(job.dropped_bytes));
            let start = log.floor_char_boundary(skipped.unwrap_or(usize::MAX));
            let end = log.floor_char_boundary(start.saturating_add(MAX_OUTPUT_BYTES));
            let lost = job.dropped_bytes.saturating_sub(offset);
            let note = if lost > 0 {
                format!("[{lost} bytes after this offset are no longer kept]\n")
            } else {
                String::new()
            };
            (note + &log[start..end], end)
        }
    };
    let next = job.dropped_bytes + next as u64;
    succeeded(
        format!("{}\nnext offset: {next}\n\n{text}", job_line(&view)),
        json!({ "kind": "jobs", "job": view, "nextOffset": next }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(log: &str, dropped_bytes: u64) -> JobSnapshot {
        JobSnapshot {
            id: "job-1".to_owned(),
            command: "build".to_owned(),
            cwd: "/work".to_owned(),
            status: JobStatus::Running,
            pid: Some(7),
            started_at: 0,
            finished_at: Some(1500),
            exit_code: None,
            signal: None,
            timed_out: false,
            persistent: false,
            log: log.to_owned(),
            log_bytes: log.len() as u64,
            dropped_bytes,
            truncated: dropped_bytes > 0,
            error: None,
        }
    }

    #[test]
    fn an_offset_stays_right_when_the_log_drops_its_start() {
        let head = "job-1 running, 1.5 s: build\n";
        let first = output(&job("one\ntwo\n", 0), Some(0), 80);
        assert_eq!(first.output, format!("{head}next offset: 8\n\none\ntwo\n"));
        let later = output(&job("two\nthree\n", 4), Some(8), 80);
        assert_eq!(later.output, format!("{head}next offset: 14\n\nthree\n"));
        let late = output(&job("three\n", 8), Some(4), 80);
        assert_eq!(
            late.output,
            format!(
                "{head}next offset: 14\n\n[4 bytes after this offset are no longer kept]\nthree\n"
            )
        );
        let beyond = output(&job("three\n", 8), Some(99), 80);
        assert_eq!(beyond.output, format!("{head}next offset: 14\n\n"));
        let end = output(&job("two\nthree\n", 4), None, 1);
        assert_eq!(
            end.output,
            format!("{head}next offset: 14\n\n[1 earlier lines omitted]\nthree")
        );
    }

    #[test]
    fn a_long_log_comes_in_pages_of_whole_characters() {
        let log = "\u{e9}".repeat(MAX_OUTPUT_BYTES);
        let page = output(&job(&log, 0), Some(1), 80);
        assert_eq!(page.data.unwrap()["nextOffset"], MAX_OUTPUT_BYTES as u64);
    }
}
