//! A command whose output brings the chat back.

use std::sync::Arc;
use std::time::Duration;

use fl_base::Result;
use fl_events::approval::PermissionAction;
use fl_ports::{ProtectText, ShellRun, Tool};
use serde::Deserialize;

use crate::app_tool::{fail, tool};
use crate::host::AgentHost;

const DEFAULT_MINUTES: u32 = 30;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Watch {
    command: String,
    description: String,
    timeout_minutes: Option<u32>,
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/monitor_command_output.json"), |host, args: Watch, context| async move {
            let (Some(monitors), Some(terminals)) = (host.monitors(), context.terminals.clone())
            else {
                return fail("Monitors need the Flecten app to be open.");
            };
            let minutes = args.timeout_minutes.unwrap_or(DEFAULT_MINUTES);
            let protect = context.provider_protection.clone().map(|protection| -> ProtectText {
                Arc::new(move |line: &str| protection.vault().protect_text(line))
            });
            let feed = monitors.monitor(context.owner_session(), &args.description, minutes, protect);
            let output = feed.clone();
            let run = ShellRun {
                command: args.command,
                cwd: None,
                background: true,
                timeout: Some(Duration::from_secs(u64::from(minutes) * 60)),
                persistent: false,
                on_output: Some(Arc::new(move |chunk: &str| output.output(chunk))),
            };
            let mut result = host.ports.shell.run(run, context).await?;
            let job = result
                .data
                .as_ref()
                .filter(|_| result.ok)
                .and_then(|data| data["job"]["id"].as_str())
                .and_then(|id| terminals.get_job(id));
            let Some(job) = job else {
                return Ok(result);
            };
            let id = job.snapshot().id;
            feed.attach(job);
            result.output = format!(
                "Watching as background job {id} for up to {minutes} minutes. What it prints brings you back to this chat, so carry on or end your turn. Stop it with bash op=\"stop\" and id=\"{id}\"."
            );
            Ok(result)
        })?
        .needs(PermissionAction::Shell)
        .shared(),
    ])
}
