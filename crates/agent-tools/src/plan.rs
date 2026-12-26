//! Plan mode: start it, write the plan, hand it to the user.

mod changes;
mod document;
mod files;
mod submit;

use std::sync::Arc;

use fl_base::{Result, utf16};
use fl_ports::{Tool, ToolContext};
use serde::Deserialize;
use serde_json::json;

use crate::app_tool::{fail, ok, tool};
use crate::host::AgentHost;
use document::{edit_section, join_title, outline, split_title};

const MAX_PLAN_UNITS: usize = 100_000;

/// Turns plan mode on or off. `approved` names the file of a plan that is now being carried out.
async fn planning(
    host: &AgentHost,
    context: &ToolContext,
    active: bool,
    approved: Option<&str>,
) -> Result<()> {
    let mut fields = json!({"sessionId": context.owner_session(), "active": active});
    if let Some(approved) = approved {
        fields["approved"] = approved.into();
    }
    host.call("plan.set", fields).await.map(drop)
}

#[derive(Deserialize)]
struct Start {}

#[derive(Deserialize)]
struct Write {
    title: Option<String>,
    text: String,
    section: Option<String>,
}

async fn write(
    host: Arc<AgentHost>,
    args: Write,
    context: ToolContext,
) -> Result<fl_events::ToolResult> {
    let section = args.section.as_deref();
    if section.is_none() && fl_base::strings::trim(&args.text).is_empty() {
        return fail("Send the whole plan in text, or name the section to remove.");
    }
    let path = files::draft_path(context.owner_session());
    // Calls of one reply run side by side, so each takes its turn before anything else.
    let _turn = tokio::select! {
        reason = context.signal.cancelled() => return Err(reason),
        turn = host.plan_writes.lock() => turn,
    };
    planning(&host, &context, true, None).await?;
    let saved = files::read(&context.cwd, &path).await?.unwrap_or_default();
    let saved = split_title(&saved);
    let (own_title, body) = match section {
        Some(section) => (None, edit_section(&saved.body, section, &args.text)),
        None => {
            let own = split_title(&args.text);
            (own.title, own.body)
        }
    };
    if utf16::len(&body) > MAX_PLAN_UNITS {
        return fail(format!(
            "The plan would pass {MAX_PLAN_UNITS} characters. Cut what holds no decision."
        ));
    }
    let title = args.title.or(own_title).or(saved.title);
    let markdown = join_title(title.as_deref(), &body);
    files::write(&context.cwd, &path, &markdown, &context.signal).await?;
    let parts = [
        format!("Plan saved to `{path}`."),
        title.map(|title| format!("# {title}")).unwrap_or_default(),
        outline(&body),
    ];
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    ok(parts.join("\n\n"))
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(
            host,
            fl_base::schema!("tools/plan_start.json"),
            |host, _: Start, context| async move {
                planning(&host, &context, true, None).await?;
                ok(fl_base::prompt!("plan-guide.md", trim).into_owned())
            },
        )?
        .trim(&["reason"])
        .shared(),
        tool(host, fl_base::schema!("tools/plan_write.json"), write)?
            .trim(&["title", "section"])
            .shared(),
        submit::tool(host)?,
    ])
}
