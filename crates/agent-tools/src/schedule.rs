//! Wake-ups and saved schedules, through the `schedules.*` commands.

use std::sync::Arc;

use fl_base::redact::redact;
use fl_base::time::{iso, local_date_time, now_ms, parse_iso};
use fl_base::{Result, utf16};
use fl_events::tool::UntrustedSource;
use fl_ports::{Tool, ToolContext, ToolRisk};
use fl_proto_services::schedule::{SchedulePauseReason, ScheduleView};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_tool::{ok, text, tool};
use crate::host::AgentHost;

const OPEN: &str = "It runs while Flecten is open.";
const PROMPT_SHOWN: usize = 300;

fn when(at: &str) -> String {
    parse_iso(at).map_or_else(|| at.to_owned(), local_date_time)
}

fn next(view: &ScheduleView) -> String {
    view.entry
        .next_run
        .as_deref()
        .map_or_else(|| "none".to_owned(), when)
}

fn described(view: &ScheduleView) -> String {
    let entry = &view.entry;
    let mut lines = vec![format!("## {}", entry.title), format!("- id: {}", entry.id)];
    lines.push(match &entry.cron {
        Some(cron) => format!("- cron: {cron} (local time)"),
        None => format!("- once{}", if entry.wake { ", a wake-up" } else { "" }),
    });
    lines.push(format!(
        "- target: {}",
        if entry.new_chat {
            "a new chat each run".to_owned()
        } else {
            format!("chat {}", entry.chat)
        }
    ));
    lines.push(format!("- enabled: {}", entry.enabled));
    if let Some(paused) = &entry.paused {
        lines.push(match paused.reason {
            SchedulePauseReason::Missed => "- paused: missed by more than seven days".to_owned(),
            SchedulePauseReason::Failures => format!(
                "- paused: failed three times. {}",
                paused.detail.as_deref().unwrap_or_default()
            ),
        });
    }
    lines.push(format!("- next run: {}", next(view)));
    if let Some(last) = &entry.last_run {
        lines.push(format!(
            "- last run: {}, {}, chat {}",
            last.outcome.as_str(),
            when(&last.at),
            last.chat
        ));
    }
    if let Some(model) = &entry.model {
        lines.push(format!("- model: {model}"));
    }
    let prompt = &entry.prompt;
    lines.push(if utf16::len(prompt) > PROMPT_SHOWN {
        format!("- prompt: {}...", utf16::head(prompt, PROMPT_SHOWN))
    } else {
        format!("- prompt: {prompt}")
    });
    lines.join("\n")
}

async fn save(host: &AgentHost, fields: Value) -> Result<ScheduleView> {
    host.read("schedules.save", fields, "schedule").await
}

/// The arguments of the call with the chat added.
fn with_chat(mut args: Value, context: &ToolContext) -> Value {
    if let Value::Object(fields) = &mut args {
        fields.insert("sessionId".into(), context.owner_session().into());
    }
    args
}

#[derive(Deserialize)]
struct Wake {
    minutes: i64,
    reason: String,
    prompt: String,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Nothing {}

fn delete_risk(args: &Value) -> Option<ToolRisk> {
    Some(ToolRisk {
        label: "Delete schedule".to_owned(),
        detail: text(args, "id").to_owned(),
    })
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(
            host,
            fl_base::schema!("tools/wake_me_later.json"),
            |host, args: Wake, context| async move {
                let fields = json!({
                    "sessionId": context.owner_session(),
                    "wake": true,
                    "title": args.reason,
                    "prompt": args.prompt,
                    "at": iso(now_ms() + args.minutes * 60_000),
                });
                let view = save(&host, fields).await?;
                ok(format!(
                    "This chat continues at {}, in {} minutes. {OPEN} End your turn now.",
                    next(&view),
                    args.minutes
                ))
            },
        )?
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/schedule_create.json"),
            |host, args: Value, context| async move {
                let view = save(&host, with_chat(args, &context)).await?;
                ok(format!(
                    "Saved {} (id {}). Next run: {}. {OPEN}",
                    redact(&view.entry.title),
                    view.entry.id,
                    next(&view)
                ))
            },
        )?
        .writes()
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/schedule_list.json"),
            |host, _: Nothing, _| async move {
                let views: Vec<ScheduleView> = host
                    .read("schedules.list", Value::Null, "schedules")
                    .await?;
                if views.is_empty() {
                    return ok("Nothing is scheduled.");
                }
                let all: Vec<_> = views.iter().map(described).collect();
                ok(redact(&all.join("\n\n")))
            },
        )?
        .reads()
        .from(UntrustedSource::File, ".flecten/schedules.json")
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/schedule_update.json"),
            |host, args: Value, _| async move {
                let view = save(&host, args).await?;
                ok(format!(
                    "Updated {} (id {}). Enabled: {}. Next run: {}.",
                    redact(&view.entry.title),
                    view.entry.id,
                    view.entry.enabled,
                    next(&view)
                ))
            },
        )?
        .writes()
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/schedule_delete.json"),
            |host, args: Id, _| async move {
                host.call("schedules.delete", json!({"id": args.id}))
                    .await?;
                ok(format!("Deleted schedule {}.", args.id))
            },
        )?
        .writes()
        .risky(delete_risk)
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/schedule_run.json"),
            |host, args: Id, _| async move {
                host.call("schedules.run", json!({"id": args.id})).await?;
                ok(format!(
                    "Schedule {} runs as soon as its chat is free.",
                    args.id
                ))
            },
        )?
        .writes()
        .shared(),
    ])
}
