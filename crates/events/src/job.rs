//! What the model and the UI see of a background command: its size and tail, not its full log.

use fl_base::json::{js_number, to_fixed};
use fl_base::strings::is_space;

pub use fl_proto::session_state::{JobStatus, SessionJob as JobView};

/// A duration such as `3.2 s` or `64 s`.
pub fn seconds(ms: f64) -> String {
    format!("{} s", to_fixed(ms / 1000.0, usize::from(ms < 10_000.0)))
}

/// One line about a job: state, exit, time and command.
pub fn job_line(job: &JobView) -> String {
    let exit = job
        .exit_code
        .map_or(String::new(), |code| format!(", exit {}", js_number(code)));
    let signal = job
        .signal
        .as_ref()
        .map_or(String::new(), |signal| format!(", signal {signal}"));
    let timeout = if job.timed_out { ", timed out" } else { "" };
    let (id, status, time) = (&job.id, job.status.as_str(), seconds(job.duration_ms));
    format!(
        "{id} {status}{exit}{signal}{timeout}, {time}: {}",
        job.command
    )
}

/// Last `lines` lines of a log; long logs keep their end, where errors and results are.
pub fn tail(log: &str, lines: usize) -> String {
    let log = log.trim_end_matches(is_space);
    if log.is_empty() {
        return "(no output yet)".to_owned();
    }
    let all: Vec<&str> = log.split('\n').collect();
    if all.len() <= lines {
        return log.to_owned();
    }
    let omitted = all.len() - lines;
    format!(
        "[{omitted} earlier lines omitted]\n{}",
        all[omitted..].join("\n")
    )
}
