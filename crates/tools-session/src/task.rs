//! `task` and `agent_chat`: starting subagents and talking with them.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::subagent::SubagentRunResult;
use fl_ports::{
    ArgumentIssue, ChatRequest, ChildChat, SubagentHost, SubagentRunOptions, SubagentStart,
    SubagentTask, Tool, ToolContext, ToolSpec,
};
use serde_json::{Value, json};

use crate::input::{at, trim_key};
use crate::task_log::task_log;
use crate::util::{self, fail};

const WAIT: u64 = 60_000;
/// More at once cost money without anybody having asked for it.
const MAX_WORKING: usize = 10;

pub fn task_tool() -> Arc<dyn Tool> {
    Arc::new(Task(util::spec(&fl_base::schema!("tools/task.json"))))
}

/// The tool of a subagent that may talk with its peers.
pub fn agent_chat_tool(chat: Arc<dyn ChildChat>) -> Arc<dyn Tool> {
    let spec = util::spec(&fl_base::schema!("tools/agent_chat.json"));
    Arc::new(AgentChat { spec, chat })
}

/// What each operation needs beside the types of the schema.
fn validate(args: &Value) -> std::result::Result<(), Vec<ArgumentIssue>> {
    let operation = util::text(args, "operation").unwrap_or("run");
    let mut required = match operation {
        "run" => vec!["agent", "prompt"],
        "list" | "receive" => vec![],
        _ => vec!["id"],
    };
    match operation {
        "send" => required.push("message"),
        "peers" => required.push("allowPeers"),
        _ => {}
    }
    let mut issues: Vec<ArgumentIssue> = required
        .into_iter()
        .filter(|key| match args.get(*key) {
            None => true,
            Some(Value::String(text)) => fl_base::strings::trim(text).is_empty(),
            Some(_) => false,
        })
        .map(|key| at(key, format!("{key} is required for {operation}")))
        .collect();
    if operation == "history" && util::int(args, "limit").is_some_and(|limit| limit > 10) {
        issues.push(at("limit", "Request at most 10 messages at once."));
    }
    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

fn call_timeout(args: &Value) -> Duration {
    Duration::from_millis(util::int(args, "timeoutMs").unwrap_or(WAIT) + 5000)
}

fn request(args: &Value) -> Result<ChatRequest> {
    Ok(fl_base::json::read(args.clone())?)
}

struct AgentChat {
    spec: ToolSpec,
    chat: Arc<dyn ChildChat>,
}

impl Tool for AgentChat {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        validate(&args).map(|()| args)
    }

    fn timeout(&self, args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(call_timeout(args))
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let chat = Arc::clone(&self.chat);
        Box::pin(async move {
            let output = chat.execute(request(&args)?, context.signal).await?;
            Ok(ToolResult::ok(output))
        })
    }
}

struct Task(ToolSpec);

impl Tool for Task {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn refine(&self, mut args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        trim_key(&mut args, "agent");
        validate(&args).map(|()| args)
    }

    fn timeout(&self, args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(call_timeout(args))
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(run(args, context))
    }
}

fn status(task: &SubagentTask, state: &str, allow_peers: bool) -> ToolResult {
    let info = &task.info;
    let data = json!({
        "kind": "subagent",
        "id": info.id,
        "name": info.name,
        "agent": info.agent,
        "state": state,
        "allowPeers": allow_peers,
    });
    ToolResult {
        data: Some(data.clone()),
        ..ToolResult::ok(data.to_string())
    }
}

fn current(task: &SubagentTask) -> ToolResult {
    status(task, task.state.as_str(), task.allow_peers)
}

fn task_result(agent: &str, result: SubagentRunResult, id: Option<&str>) -> ToolResult {
    let mut data = json!({ "kind": "subagent", "agent": agent, "usage": result.usage });
    if let Some(id) = id {
        data["id"] = id.into();
    }
    if !result.ok {
        let error = result
            .error
            .unwrap_or_else(|| format!("Subagent \"{agent}\" failed."));
        data["error"] = error.clone().into();
        return ToolResult {
            output: result.summary,
            data: Some(data),
            ..fail(error)
        };
    }
    if let Some(value) = result.data {
        data["data"] = value;
    }
    ToolResult {
        data: Some(data),
        ..ToolResult::ok(result.summary)
    }
}

async fn wait_for(
    host: &dyn SubagentHost,
    task: &SubagentTask,
    signal: Abort,
    args: &Value,
) -> Result<ToolResult> {
    let timeout = Duration::from_millis(util::int(args, "timeoutMs").unwrap_or(WAIT));
    let task = host.wait(&task.info.id, timeout, signal).await?;
    let Some(result) = task.result.clone() else {
        return Ok(current(&task));
    };
    let info = &task.info;
    let mut out = task_result(&info.agent, result, Some(&info.id));
    let notice = json!({ "id": info.id, "name": info.name, "agent": info.agent, "state": task.state.as_str() });
    out.notice = Some(notice.to_string());
    if let Some(Value::Object(data)) = &mut out.data {
        data.insert("name".into(), info.name.clone().into());
    }
    Ok(out)
}

/// An operation on the subagents that exist.
async fn manage(
    operation: &str,
    args: Value,
    context: &ToolContext,
    signal: Abort,
) -> Result<ToolResult> {
    let Some(host) = &context.subagents else {
        return Ok(fail("No subagent session."));
    };
    if matches!(operation, "send" | "history" | "receive") {
        return Ok(match host.communicate(request(&args)?, signal).await {
            Ok(output) => ToolResult::ok(output),
            Err(error) => fail(error.message),
        });
    }
    let Some(task) = util::text(&args, "id").and_then(|id| host.get(id)) else {
        return Ok(fail("Unknown subagent. Use operation=list."));
    };
    let id = task.info.id.as_str();
    let allowed = util::flag(&args, "allowPeers");
    let changed = match operation {
        "log" => return task_log(&task.info, &args, context).await,
        "wait" => return wait_for(host.as_ref(), &task, signal, &args).await,
        "delete" => {
            fl_base::abortable(host.delete(id), &signal).await?;
            return Ok(status(&task, "deleted", task.allow_peers));
        }
        "peers" => match allowed {
            Some(allowed) => host.allow_peers(id, allowed),
            None => return Ok(fail("allowPeers required.")),
        },
        "stop" => host.stop(id),
        _ => host.pause(id, operation == "pause"),
    };
    Ok(match host.get(id) {
        Some(task) if changed => current(&task),
        _ => fail("Subagent is no longer running."),
    })
}

async fn run(args: Value, context: ToolContext) -> Result<ToolResult> {
    let signal = match &context.wait_signal {
        Some(wait) => Abort::any(&[context.signal.clone(), wait.clone()]),
        None => context.signal.clone(),
    };
    if signal.is_aborted() {
        return Ok(fail("Task cancelled before starting subagent."));
    }
    let operation = util::text(&args, "operation").unwrap_or("run").to_owned();
    if operation == "list" {
        let list = context
            .subagents
            .as_ref()
            .map_or_else(|| json!([]), |host| host.list());
        return Ok(ToolResult::ok(list.to_string()));
    }
    if operation != "run" {
        return manage(&operation, args, &context, signal).await;
    }
    let (Some(agent), Some(prompt)) = (util::text(&args, "agent"), util::text(&args, "prompt"))
    else {
        return Ok(fail("agent and prompt are required for run."));
    };
    let Some(factory) = &context.subagent_runner else {
        return Ok(fail(
            "The task tool is unavailable: no subagent runner factory is configured in ToolContext.",
        ));
    };
    let invocation = factory(&context);
    let parent_context = util::text(&args, "context").map(str::to_owned);
    if let Some(host) = &context.subagents {
        let working = host.list().as_array().map_or(0, |list| {
            let ended = ["succeeded", "failed", "stopped"];
            list.iter()
                .filter(|task| !ended.contains(&task["state"].as_str().unwrap_or_default()))
                .count()
        });
        if working >= MAX_WORKING {
            return Ok(fail(format!(
                "{working} subagents already work. Wait for one of them or stop one first."
            )));
        }
        let call_id = context
            .call_id
            .as_deref()
            .map_or_else(|| fl_base::hash::new_id("call"), str::to_owned);
        let start = SubagentStart {
            agent: agent.to_owned(),
            prompt: prompt.to_owned(),
            context: parent_context,
            allow_peers: util::flag(&args, "allowPeers"),
        };
        let task = host.start(start, invocation, &context.session_id, &call_id);
        if util::flag(&args, "background") == Some(true) {
            return Ok(current(&task));
        }
        return wait_for(host.as_ref(), &task, signal, &args).await;
    }
    let signal = match invocation.signal {
        Some(own) => Abort::any(&[context.signal.clone(), own]),
        None => context.signal.clone(),
    };
    let options = SubagentRunOptions {
        run_child: invocation.run_child,
        signal: Some(signal),
        parent_context,
        chat: None,
        session_id: None,
        on_event: None,
    };
    let result = invocation.runner.run(agent, prompt, options).await;
    Ok(task_result(agent, result, None))
}
