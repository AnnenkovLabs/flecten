//! Disk use of Flecten's data, its cleanup, and keeping the computer awake.

mod cleanup;
mod measure;

pub(crate) use cleanup::Cleanup;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_base::paths::{resolve_state_root, scratch_root};
use fl_base::{Abort, Error, Result, task};
use fl_events::ToolResult;
use fl_ports::{Tool, ToolContext, ToolRisk};
use serde::Deserialize;
use serde_json::Value;

use crate::app_tool::{fail, ok, text, tool};
use crate::host::{AgentHost, locked};
use crate::worktree::sandboxes;
use cleanup::{Kind, Scope, plan};
use measure::{Size, bytes, entries, free_bytes, measure};

const MEASURE: Duration = Duration::from_secs(20);
const NAMES: [&str; 7] = [
    "Chats",
    "Trash",
    "Checkpoints",
    "Sandboxes",
    "Caches",
    "Scratch files",
    "Other",
];

fn named(folder: &str) -> usize {
    let name = match folder {
        "sessions" => "Chats",
        "trash" => "Trash",
        "checkpoints" | "shadow" => "Checkpoints",
        "cache" => "Caches",
        _ => "Other",
    };
    NAMES
        .iter()
        .position(|known| *known == name)
        .unwrap_or_default()
}

async fn project_root(host: &AgentHost) -> Result<PathBuf> {
    let reply = host.call("settings.get", Value::Null).await?;
    reply
        .get("settings")
        .and_then(|settings| settings["info"]["cwd"].as_str())
        .map(PathBuf::from)
        .ok_or_else(|| Error::internal("Flecten returned no settings."))
}

fn report(project: PathBuf, boxes: Vec<PathBuf>, signal: &Abort) -> Result<String> {
    let state = resolve_state_root(&project);
    let deadline = Instant::now() + MEASURE;
    let mut sizes = [Size::default(); NAMES.len()];
    let mut logs = Size::default();
    for chat in entries(&state.join("sessions"))? {
        logs.add(measure(&chat.join("logs"), signal, deadline)?);
    }
    for path in entries(&state)? {
        let folder = path.file_name().unwrap_or_default().to_string_lossy();
        sizes[named(&folder)].add(measure(&path, signal, deadline)?);
    }
    sizes[5].add(measure(&scratch_root(&project), signal, deadline)?);
    for path in boxes {
        sizes[3].add(measure(&path, signal, deadline)?);
    }
    let mut total = Size::default();
    let line = |name: &str, size: &Size| {
        let more = if size.partial { " or more" } else { "" };
        format!(
            "- {name}: {}{more} in {} files",
            bytes(size.bytes),
            size.files
        )
    };
    let mut lines = vec!["# Flecten storage for this project".to_owned()];
    for (name, size) in NAMES.iter().zip(&sizes) {
        total.add(*size);
        lines.push(line(name, size));
    }
    lines.push(line("Total", &total));
    lines.push(format!(
        "Tool output logs, part of Chats: {}",
        bytes(logs.bytes)
    ));
    lines.push(format!("Free disk space: {}", bytes(free_bytes(&project)?)));
    if total.partial {
        lines.push(format!(
            "Measuring stopped after {} seconds, so sizes marked \"or more\" are incomplete.",
            MEASURE.as_secs()
        ));
    }
    Ok(lines.join("\n"))
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Clean {
    what: Kind,
    older_than_days: u32,
}

#[derive(Deserialize)]
struct Keep {
    minutes: u32,
}

/// The arguments as `risk` sees them; the chat of the call is kept in the plan.
fn key(what: &str, days: u64) -> String {
    format!("{what} {days}")
}

fn wire(kind: Kind) -> &'static str {
    match kind {
        Kind::Trash => "trash",
        Kind::Checkpoints => "checkpoints",
        Kind::FinishedSandboxes => "finished_sandboxes",
        Kind::Logs => "logs",
        Kind::Caches => "caches",
    }
}

async fn usage(host: Arc<AgentHost>, _: Nothing, context: ToolContext) -> Result<ToolResult> {
    let project = project_root(&host).await?;
    let boxes = sandboxes(&host).await?;
    let boxes = boxes
        .into_iter()
        .map(|item| PathBuf::from(item.record.path))
        .collect();
    let signal = context.signal.clone();
    let work = move || report(project, boxes, &signal);
    ok(task::blocking("storage usage", Box::new(work)).await?)
}

async fn clean(host: Arc<AgentHost>, args: Clean, context: ToolContext) -> Result<ToolResult> {
    let key = key(wire(args.what), args.older_than_days.into());
    let caller = context.owner_session();
    if let Some(planned) = host
        .cleanups
        .take_if(&key, |planned| planned.chat == caller)
    {
        return ok(planned.run(&host, &context).await?);
    }
    let scope = Scope {
        host: &host,
        project: project_root(&host).await?,
        older_than_days: args.older_than_days,
        context: &context,
        deadline: Instant::now() + MEASURE,
    };
    let planned = plan(args.what, scope).await?;
    if planned.count == 0 {
        return ok(format!("Nothing to remove. Found: {}", planned.detail));
    }
    let output = format!(
        "Nothing is removed yet. This would go: {}\n{} This cannot be undone.\nCall storage_cleanup again with the same arguments to remove it; the user is asked with these numbers.",
        planned.detail, planned.lost
    );
    host.cleanups.offer(key, planned);
    ok(output)
}

async fn keep_awake(host: Arc<AgentHost>, args: Keep, _: ToolContext) -> Result<ToolResult> {
    // The old hold ends before a new one is asked for.
    locked(&host.awake_hold).take();
    if args.minutes == 0 {
        return ok("The computer may sleep as usual again.");
    }
    let duration = Duration::from_secs(u64::from(args.minutes) * 60);
    let Some(hold) = host.ports.awake.hold(duration).await else {
        return fail(
            "This computer did not accept a request to stay awake. The user can change the sleep setting of the system for the time of the work.",
        );
    };
    *locked(&host.awake_hold) = Some(hold);
    let until = fl_base::time::now_ms() + i64::from(args.minutes) * 60_000;
    ok(format!(
        "The computer stays awake for {} minutes, until {}. The screen may still turn off.",
        args.minutes,
        fl_base::time::local_clock(until)
    ))
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    let planned = host.clone();
    Ok(vec![
        tool(host, fl_base::schema!("tools/storage_usage.json"), usage)?
            .reads()
            .limit(MEASURE * 2)
            .shared(),
        tool(host, fl_base::schema!("tools/storage_cleanup.json"), clean)?
            .writes()
            .limit(MEASURE * 6)
            .risky(move |args| {
                let key = key(text(args, "what"), args["olderThanDays"].as_u64()?);
                let cleanup = planned.cleanups.name(&key)?;
                Some(ToolRisk {
                    label: "Delete stored data".to_owned(),
                    detail: format!("{} {} This cannot be undone.", cleanup.detail, cleanup.lost),
                })
            })
            .shared(),
        tool(host, fl_base::schema!("tools/keep_awake.json"), keep_awake)?.shared(),
    ])
}
