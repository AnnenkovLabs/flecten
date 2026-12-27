//! What a chat reads when it is brought back.

use fl_base::time::{duration_text, local_date_time};
use fl_base::{prompt, redact::redact};
use fl_context::wrap_untrusted;
use fl_events::job::{JobView, job_line};
use fl_events::tool::{Provenance, UntrustedSource};
use fl_proto_services::schedule::ScheduleEntry;

use super::edit::planned;
use super::monitor::MonitorReport;

/// Being this late is worth telling: the task may mean something else by now.
const LATE_MS: i64 = 120_000;

/// News of a chat that lives only as long as Flecten does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum News {
    Monitor(MonitorReport),
    Job(Box<JobView>),
    /// Its id and whether it did the task.
    Subagent(String, bool),
}

fn scheduled(entry: &ScheduleEntry, now: i64) -> String {
    // "Run now" comes before the planned time.
    let due = planned(entry).map_or(now, |at| at.min(now));
    let kind = if entry.wake {
        "Wake-up"
    } else {
        "Scheduled task"
    };
    let mut lines = vec![format!("## {kind}: {}", entry.title), String::new()];
    if !entry.wake {
        lines.push(format!("- Schedule id: {}", entry.id));
    }
    lines.push(format!("- Due: {}", local_date_time(due)));
    if now - due > LATE_MS {
        let late = duration_text(now - due);
        lines.push(format!(
            "- Late by: {late}, because Flecten was closed or this chat was busy."
        ));
    }
    lines.extend([String::new(), entry.prompt.clone()]);
    lines.join("\n")
}

fn job_news(job: &JobView) -> String {
    format!(
        "## Background command finished\n\n{}\nRead its output with the `bash` tool, op output, id {}.",
        redact(&job_line(job)),
        job.id
    )
}

fn subagent_news(id: &str, ok: bool) -> String {
    let end = if ok { "finished" } else { "failed" };
    format!(
        "## Subagent {end}\n\n- Subagent identifier: {id}\n\nRead its result with the `task` tool, operation wait."
    )
}

fn monitor_news(report: &MonitorReport) -> String {
    let job = &report.job;
    let mut lines = vec![
        format!("## Monitor: {}", report.description),
        String::new(),
        format!("- Job identifier: {job}"),
    ];
    if report.omitted > 0 {
        lines.push(format!("- Earlier lines left out: {}", report.omitted));
    }
    if !report.lines.is_empty() {
        let source = Provenance {
            source: UntrustedSource::Shell,
            reference: Some(format!("job {job}")),
        };
        let text = report.lines.join("\n");
        lines.extend([String::new(), wrap_untrusted(&redact(&text), &source)]);
    }
    if let Some(ended) = &report.ended {
        lines.extend([String::new(), ended.clone()]);
    }
    lines.join("\n")
}

/// One internal run for everything that waited for a chat.
pub(crate) fn wake_prompt(entries: &[ScheduleEntry], news: &[News], now: i64) -> String {
    let mut parts = vec![prompt!("schedule-wake.md", trim).to_string()];
    parts.extend(entries.iter().map(|entry| scheduled(entry, now)));
    parts.extend(news.iter().map(|news| match news {
        News::Job(job) => job_news(job),
        News::Subagent(id, ok) => subagent_news(id, *ok),
        News::Monitor(report) => monitor_news(report),
    }));
    parts.join("\n\n")
}
