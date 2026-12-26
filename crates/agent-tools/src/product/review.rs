//! `review_start` and `review_results`: the code review that runs in the background.

use std::sync::Arc;

use fl_base::Result;
use fl_base::json::js_number;
use fl_base::redact::redact;
use fl_events::ToolResult;
use fl_events::tool::UntrustedSource;
use fl_ports::{Tool, ToolContext};
use fl_proto_services::review::{ReviewReply, ReviewTarget, ReviewTriage};
use fl_proto_services::review_run::{
    ReviewJobStatus, ReviewRun, ReviewRunStatus, ReviewVerification,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_tool::{ok, tool};
use crate::host::AgentHost;

/// The lenses the review panel keeps on the board.
const EVERYDAY_LENSES: [&str; 5] = [
    "correctness",
    "security",
    "performance",
    "maintainability",
    "tests",
];
const FINDING_LIMIT: usize = 30;

fn run_text(run: &ReviewRun) -> String {
    let open: Vec<_> = run
        .findings
        .iter()
        .filter(|finding| {
            !matches!(
                finding.verification,
                ReviewVerification::Refuted | ReviewVerification::Duplicate
            ) && matches!(finding.triage, ReviewTriage::Open | ReviewTriage::Fixing)
        })
        .collect();
    let done = run
        .jobs
        .iter()
        .filter(|job| job.status == ReviewJobStatus::Done)
        .count();
    let running = run.status == ReviewRunStatus::Running;
    let mut lines = vec![format!("# Review {}: {}", run.id, run.status.as_str())];
    if running {
        lines.push(format!(
            "Stage {}, {done} of {} agents done. Ask again later.",
            run.stage.as_str(),
            run.jobs.len()
        ));
    }
    if let Some(error) = run.error.as_deref().filter(|error| !error.is_empty()) {
        lines.push(format!("Error: {error}"));
    }
    if let Some(verdict) = run.verdict {
        let score = run.score.map_or_else(|| "none".to_owned(), js_number);
        lines.push(format!("Verdict: {}, score {score}", verdict.as_str()));
    }
    if run.incomplete && !running {
        lines.push("Parts were not reviewed, so this run cannot count as clean.".to_owned());
    }
    lines.extend(run.summary.clone().filter(|summary| !summary.is_empty()));
    lines.push(format!("## Open findings ({})", open.len()));
    lines.extend(open.iter().take(FINDING_LIMIT).map(|finding| {
        let suggestion = finding
            .suggestion
            .as_deref()
            .filter(|suggestion| !suggestion.is_empty())
            .map(|suggestion| format!("\n  Suggestion: {suggestion}"))
            .unwrap_or_default();
        format!(
            "- [{}] {} ({}:{})\n  {}{suggestion}",
            finding.severity.as_str(),
            finding.title,
            finding.file,
            finding.start_line,
            finding.body
        )
    }));
    if open.len() > FINDING_LIMIT {
        lines.push(format!(
            "And {} more in the Code review view.",
            open.len() - FINDING_LIMIT
        ));
    }
    lines.join("\n")
}

#[derive(Deserialize)]
struct Start {
    target: Option<String>,
    paths: Option<Vec<String>>,
    focus: Option<String>,
}

#[derive(Deserialize)]
struct Results {
    id: Option<String>,
}

async fn start(host: Arc<AgentHost>, args: Start, _: ToolContext) -> Result<ToolResult> {
    let named = args.target.unwrap_or_else(|| "uncommitted".to_owned());
    let (target, what) = match args.paths {
        Some(paths) => {
            let what = paths.join(", ");
            (ReviewTarget::Paths { paths, title: None }, what)
        }
        None => {
            let target: ReviewTarget = fl_base::json::read(json!({"kind": named}))?;
            (target, named)
        }
    };
    let lenses: Vec<_> = EVERYDAY_LENSES
        .iter()
        .map(|id| json!({"kind": "builtin", "id": id}))
        .collect();
    let mut fields = json!({"target": target, "lenses": lenses, "mode": "single"});
    if let Some(focus) = args.focus {
        fields["note"] = focus.into();
    }
    let review: ReviewReply = host.read("review.start", fields, "review").await?;
    let id = review
        .run
        .map_or_else(|| "undefined".to_owned(), |run| run.id);
    ok(format!(
        "Review {id} of {what} started. It runs in the background; call review_results for the findings. The user follows it in Code review in the sidebar."
    ))
}

async fn results(host: Arc<AgentHost>, args: Results, _: ToolContext) -> Result<ToolResult> {
    let wanted = match args.id {
        Some(id) => Some(id),
        None => {
            let review: ReviewReply = host.read("review.list", Value::Null, "review").await?;
            review
                .runs
                .unwrap_or_default()
                .into_iter()
                .reduce(|newest, run| {
                    if run.created_at > newest.created_at {
                        run
                    } else {
                        newest
                    }
                })
                .map(|run| run.id)
        }
    };
    let Some(id) = wanted else {
        return ok("No review has run in this project yet.");
    };
    let review: ReviewReply = host.read("review.get", json!({"id": id}), "review").await?;
    match review.run {
        Some(run) => ok(redact(&run_text(&run))),
        None => ok("That review run was not found."),
    }
}

pub(super) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/review_start.json"), start)?
            .reads()
            .shared(),
        tool(host, fl_base::schema!("tools/review_results.json"), results)?
            .reads()
            .from(UntrustedSource::File, "code review")
            .shared(),
    ])
}
