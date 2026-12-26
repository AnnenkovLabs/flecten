//! A second look at the changes, by a model that sees only the task, the diff and the last check.

use std::sync::Arc;
use std::time::Duration;

use fl_agent_context::LoopOptions;
use fl_base::markdown::markdown_code;
use fl_base::strings::trim;
use fl_base::{Result, abortable, prompt, utf16};
use fl_events::event::UsagePurpose;
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_events::{EventKind, Message};
use futures_util::StreamExt;
use serde_json::Value;

use crate::changes::WorkspaceDiff;

const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_TOKENS: u64 = 1024;
const MAX_TASK: usize = 4000;
const MAX_CHECK: usize = 2000;
const MAX_ISSUES: usize = 3;
/// A checked change of one file with fewer lines needs no second look.
const TRIVIAL_LINES: usize = 10;

pub(crate) struct CriticTask<'a> {
    pub task: &'a str,
    pub diff: &'a WorkspaceDiff,
    /// Whether the last check passed, and what it said.
    pub check: Option<(bool, &'a str)>,
}

struct Defects {
    summary: String,
    issues: Vec<(String, String)>,
}

/// What the model has to repair, or nothing. A critic that cannot answer finds nothing.
pub(crate) async fn review(task: CriticTask<'_>, options: &LoopOptions) -> Option<String> {
    let has_passed = task.check.is_some_and(|(has_passed, _)| has_passed);
    let is_trivial = has_passed && task.diff.files <= 1 && task.diff.lines < TRIVIAL_LINES;
    if task.diff.text.is_empty() || is_trivial {
        return None;
    }
    let answer = ask(&task, options).await.ok()?;
    let defects = defects_of(&answer)?;
    let mut lines = vec![
        "<system-reminder>".to_owned(),
        format!("Independent diff review reported FAIL: {}", defects.summary),
        "Address these concrete issues and re-verify before completing:".to_owned(),
    ];
    let issues = defects.issues.iter().enumerate();
    lines.extend(
        issues.map(|(index, (place, detail))| format!("{}. [{place}] {detail}", index + 1)),
    );
    lines.push("</system-reminder>".to_owned());
    Some(lines.join("\n"))
}

fn question(task: &CriticTask<'_>) -> String {
    let check = match task.check {
        Some((_, summary)) => utf16::head(summary, MAX_CHECK),
        None => "No verification command recorded.",
    };
    [
        "# Task Requirement",
        utf16::head(task.task, MAX_TASK),
        "",
        "# Latest Verification",
        check,
        "",
        "# Workspace Git Diff",
        &markdown_code(&task.diff.text, "diff"),
    ]
    .join("\n")
}

async fn ask(task: &CriticTask<'_>, options: &LoopOptions) -> Result<String> {
    let base = &options.base;
    let provider = &base.provider;
    let request = ModelRequest {
        model: provider.model().to_owned(),
        system: prompt!("diff-critic.md", trim).to_string(),
        messages: Arc::new(vec![Message::user(question(task))]),
        max_tokens: MAX_TOKENS,
        ..ModelRequest::default()
    };
    let signal = base.signal.with_timeout(TIMEOUT);
    let mut stream = provider.stream(request, signal.clone(), None);
    let mut has_receipt = false;
    let reading = async {
        let mut text = String::new();
        while let Some(event) = stream.next().await {
            match event? {
                ModelEvent::Text { delta } => text.push_str(&delta),
                ModelEvent::Usage {
                    provider: answered,
                    model,
                    usage,
                    ..
                } => {
                    has_receipt = true;
                    (base.emit)(EventKind::Usage {
                        usage,
                        purpose: Some(UsagePurpose::SmallTasks),
                        provider: Some(answered.unwrap_or_else(|| provider.id().to_owned())),
                        model: Some(model.unwrap_or_else(|| provider.model().to_owned())),
                        duration_ms: None,
                    });
                }
                _ => {}
            }
        }
        Ok(text)
    };
    let text = abortable(Box::pin(reading), &signal).await;
    if !has_receipt {
        (base.emit)(EventKind::UsageUnavailable {
            purpose: Some(UsagePurpose::SmallTasks),
            provider: Some(provider.id().to_owned()),
            model: Some(provider.model().to_owned()),
        });
    }
    text
}

/// The defects of a FAIL that names some. Anything else counts as a pass.
fn defects_of(answer: &str) -> Option<Defects> {
    let (start, end) = (answer.find('{')?, answer.rfind('}')?);
    let verdict: Value = serde_json::from_str(answer.get(start..=end)?).ok()?;
    if verdict.get("verdict")? != "FAIL" {
        return None;
    }
    let issues = verdict.get("issues")?.as_array()?.iter().take(MAX_ISSUES);
    let issues: Vec<_> = issues
        .filter_map(|issue| {
            let text = |key: &str| Some(trim(issue.get(key)?.as_str()?).to_owned());
            Some((text("location")?, text("detail")?))
        })
        .collect();
    let summary = verdict.get("summary").and_then(Value::as_str).map(trim);
    let summary = summary.filter(|summary| !summary.is_empty());
    (!issues.is_empty()).then(|| Defects {
        summary: summary
            .unwrap_or("Critic found actionable defects.")
            .to_owned(),
        issues,
    })
}

#[cfg(test)]
mod tests {
    use super::defects_of;

    #[test]
    fn only_a_failure_with_issues_counts() {
        let answer = "Here:\n```json\n{\"verdict\":\"FAIL\",\"summary\":\" Broken \",\"issues\":[{\"location\":\"a.ts:1\",\"detail\":\"x\"},{\"location\":2},{\"location\":\"b\",\"detail\":\"y\"},{\"location\":\"c\",\"detail\":\"z\"}]}\n```";
        let defects = defects_of(answer).unwrap();
        assert_eq!(defects.summary, "Broken");
        assert_eq!(defects.issues.len(), 2);
        assert!(defects_of("{\"verdict\":\"FAIL\",\"issues\":[]}").is_none());
        assert!(
            defects_of("{\"verdict\":\"PASS\",\"issues\":[{\"location\":\"a\",\"detail\":\"b\"}]}")
                .is_none()
        );
        assert!(defects_of("no json").is_none() && defects_of("} {").is_none());
    }
}
