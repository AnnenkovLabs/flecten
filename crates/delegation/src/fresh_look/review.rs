//! The reviewer: what it gets to see, and its run as a subagent of the chat.

use std::sync::Arc;

use fl_base::hash::new_id;
use fl_base::json::stringify;
use fl_base::markdown::markdown_excerpt;
use fl_base::{Abort, prompt, schema, utf16};
use fl_events::Message;
use fl_events::approval::{PermissionAction, PermissionPolicy};
use fl_events::subagent::SubagentSpec;
use fl_ports::{SubagentChildRequest, SubagentInvocation, SubagentStart, ToolContext};
use fl_proto::fresh_look::{FRESH_LOOK_AGENT, Opinion};

use super::trace::WorkTrace;
use crate::subagents::{RegistryRunner, SubagentRegistry, spec};

// shortcut: fixed excerpts of long requests and outputs, enough while the reviewer can open the
// files; choose them by the window of its model when a real request does not fit.
const MAX_REQUEST_BYTES: usize = 24_000;
const MAX_REPORT_BYTES: usize = 16_000;
const MAX_COMMAND_BYTES: usize = 2_000;
const MAX_FILES: usize = 200;

/// One objection with what the author did about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exchange {
    pub objection: String,
    pub answer: String,
}

/// Everything the reviewer is told, as Markdown.
pub fn review_material(
    messages: &[Message],
    report: &str,
    trace: &WorkTrace,
    earlier: &[Exchange],
) -> String {
    let order = [("Order", Some("oldest first, later messages win".to_owned()))];
    let mut parts = vec![
        markdown_excerpt(
            "What was asked",
            &order,
            &requests(messages),
            MAX_REQUEST_BYTES,
        ),
        markdown_excerpt("What the author reports", &[], report, MAX_REPORT_BYTES),
    ];
    let files = trace.files();
    if !files.is_empty() {
        let recent = files.iter().skip(files.len().saturating_sub(MAX_FILES));
        let lines: Vec<String> = recent.map(|path| format!("- {path}")).collect();
        parts.push(format!(
            "## Files the author changed\n\n{}",
            lines.join("\n")
        ));
    }
    for (call, result) in trace.commands() {
        let input = stringify(&call.args);
        let outcome = if result.ok { "succeeded" } else { "failed" };
        let output = [Some(result.output.as_str()), result.error.as_deref()];
        let output: Vec<&str> = output
            .into_iter()
            .flatten()
            .filter(|text| !text.is_empty())
            .collect();
        parts.push(markdown_excerpt(
            "Command the author ran",
            &[
                (
                    "Input",
                    Some(utf16::head(&input, MAX_COMMAND_BYTES).to_owned()),
                ),
                ("Outcome", Some(outcome.to_owned())),
            ],
            &output.join("\n"),
            MAX_COMMAND_BYTES,
        ));
    }
    for Exchange { objection, answer } in earlier {
        parts.push(markdown_excerpt(
            "Earlier objection",
            &[],
            objection,
            MAX_REPORT_BYTES,
        ));
        let title = "What the author did and answered";
        parts.push(markdown_excerpt(title, &[], answer, MAX_REPORT_BYTES));
    }
    parts.join("\n\n")
}

/// The person's own messages. Notices of the harness carry no time of sending.
fn requests(messages: &[Message]) -> String {
    let texts: Vec<&str> = messages
        .iter()
        .filter_map(|message| match message {
            Message::User(user) if !user.synthetic && user.sent_at.is_some() => {
                Some(user.content.as_str())
            }
            _ => None,
        })
        .collect();
    texts.join("\n\n---\n\n")
}

/// Lets a reviewer judge the material. It runs as a child of the chat, so its transcript, cost and
/// time are visible like any other. The error says in words why there is no opinion.
pub(super) async fn take_fresh_look(
    material: String,
    context: &ToolContext,
    signal: &Abort,
) -> Result<Opinion, String> {
    let (Some(subagents), Some(factory)) = (&context.subagents, &context.subagent_runner) else {
        return Err("no reviewer is available in this session".to_owned());
    };
    let context = ToolContext {
        signal: signal.clone(),
        ..context.clone()
    };
    let SubagentInvocation { run_child, .. } = factory(&context);
    let task = subagents.start(
        SubagentStart {
            agent: FRESH_LOOK_AGENT.to_owned(),
            prompt: material,
            ..SubagentStart::default()
        },
        SubagentInvocation {
            runner: Arc::new(reviewer()?),
            // Without the team chat: an author who can talk to the reviewer spoils the fresh look.
            run_child: Arc::new(move |request| {
                run_child(SubagentChildRequest {
                    chat: None,
                    ..request
                })
            }),
            signal: None,
        },
        &context.session_id,
        &new_id("call"),
    );
    // The author gets the opinion itself, not a status line about a finished child.
    let mut end = subagents.finish(&task.info.id);
    let result = tokio::select! {
        result = &mut end => result,
        _ = signal.cancelled() => {
            subagents.stop(&task.info.id);
            end.await
        }
    };
    let result = result.map_err(|error| error.message)?;
    let failed = "the reviewer failed";
    if !result.ok {
        return Err(result.error.unwrap_or_else(|| failed.to_owned()));
    }
    let opinion = result.data.and_then(|data| Opinion::parse(data).ok());
    opinion.ok_or_else(|| failed.to_owned())
}

/// Kept out of the catalog of the model: an author does not choose or brief its reviewer.
fn reviewer() -> Result<RegistryRunner, String> {
    use PermissionAction::{Network, Read, Shell, Write};
    use PermissionPolicy::{Allow, Deny};
    let spec: SubagentSpec = spec(
        FRESH_LOOK_AGENT,
        "Fresh look",
        "Independent read-only look at a result that its author calls finished.",
        prompt!("fresh-look/review.md", trim),
        &["read", "media_read", "grep", "glob", "lsp"],
        &[(Read, Allow), (Write, Deny), (Shell, Deny), (Network, Deny)],
        schema!("model/subagent-result.fresh-look.json"),
    );
    let registry = SubagentRegistry::new(vec![spec]).map_err(|error| error.message)?;
    Ok(RegistryRunner::new(Arc::new(registry)))
}
