//! The operations on terminals.

use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::Duration;

use fl_base::{Error, Result, utf16};
use fl_events::ToolResult;
use fl_ports::{
    OsSandbox, TerminalSession, TerminalSnapshot, TerminalStart, Terminals, ToolContext,
};
use fl_tool_util::{prepare_scratch, resolve_tool_path};
use serde_json::{Value, json};

use super::command::type_command;
use super::wait::write_and_wait;
use super::{MAX_WAIT, TerminalArgs, TerminalOp};
use crate::checkpoint::{ShellStep, with_checkpoint};
use crate::environment::{scratch_variables, session_variables, with_scratch};
use crate::support::{failed, is_blank, succeeded};

const MAX_SCREEN_CHARS: usize = 20_000;

/// What the commands of a terminal could touch when it was opened.
#[derive(Clone, PartialEq)]
struct Reach {
    sandbox: Option<Arc<OsSandbox>>,
    scratch: Option<Arc<Path>>,
}

struct Opened {
    session: Weak<dyn TerminalSession>,
    reach: Reach,
}

/// The terminals that a tool opened and that are still there.
static OPENED: LazyLock<Mutex<Vec<Opened>>> = LazyLock::new(Mutex::default);

fn remember(session: &Arc<dyn TerminalSession>, reach: Reach) {
    let mut opened = OPENED.lock().unwrap_or_else(PoisonError::into_inner);
    opened.retain(|known| known.session.strong_count() > 0);
    let session = Arc::downgrade(session);
    opened.push(Opened { session, reach });
}

fn reach_of(session: &Arc<dyn TerminalSession>) -> Option<Reach> {
    let opened = OPENED.lock().unwrap_or_else(PoisonError::into_inner);
    // The memory of a session that is gone is not reused while its weak pointer is kept.
    let same = |known: &&Opened| std::ptr::addr_eq(known.session.as_ptr(), Arc::as_ptr(session));
    opened.iter().find(same).map(|known| known.reach.clone())
}

/// Runs a call. `run` and `write` change the workspace as bash does, so they get a checkpoint too.
pub(crate) async fn run_terminal(args: TerminalArgs, context: &ToolContext) -> Result<ToolResult> {
    let typed = match args.op {
        TerminalOp::Run => args.command.as_deref(),
        TerminalOp::Write => args.input.as_deref(),
        _ => None,
    };
    let Some(command) = typed.filter(|text| !is_blank(Some(text))) else {
        return operate(&args, context).await;
    };
    let id = args.id.as_deref().unwrap_or("default");
    let open = context
        .terminals
        .as_ref()
        .and_then(|terminals| terminals.get(id));
    let cwd = open.map(|session| session.snapshot().cwd);
    let cwd = cwd.as_deref().map_or(&*context.cwd, Path::new);
    let step = ShellStep {
        tool: "terminal",
        command,
        cwd,
    };
    with_checkpoint(context, step, operate(&args, context)).await
}

async fn operate(args: &TerminalArgs, context: &ToolContext) -> Result<ToolResult> {
    if context.signal.is_aborted() {
        return Ok(failed("Terminal operation aborted"));
    }
    if args.op == TerminalOp::Run && is_blank(args.command.as_deref()) {
        return Ok(failed("run needs command"));
    }
    let Some(terminals) = &context.terminals else {
        return Ok(failed(
            "Persistent terminal is not available in this session",
        ));
    };
    let id = args.id.as_deref().unwrap_or("default");
    match args.op {
        TerminalOp::List => return Ok(list(terminals.as_ref())),
        TerminalOp::Kill => {
            let closed = terminals.get(id).is_some();
            terminals.close(id).await;
            let state = if closed { "closed" } else { "was not running" };
            let data = json!({ "kind": "terminal", "id": id, "closed": closed });
            return Ok(succeeded(format!("Terminal {id} {state}."), data));
        }
        _ => {}
    }
    let reach = Reach {
        sandbox: context.current_boundary().os_sandbox,
        scratch: context.scratch_dir.clone(),
    };
    let types = matches!(args.op, TerminalOp::Run | TerminalOp::Write);
    let mut session = terminals.get(id);
    if let Some(open) = &session {
        if types && reach_of(open).is_some_and(|known| known != reach) {
            return Ok(failed(
                "Execution boundary changed. Close this terminal and start a new one before sending another command.",
            ));
        }
        let running = args.op == TerminalOp::Read || open.snapshot().running;
        if !running && args.op == TerminalOp::Run {
            terminals.close(id).await;
        }
        if !running {
            session = None;
        }
    }
    let session = match session {
        Some(session) => session,
        None if args.op == TerminalOp::Run => match open(id, args, context, reach) {
            Ok(session) => session,
            Err(error) => return Ok(failed(format!("Cannot start terminal: {}", error.message))),
        },
        None => return Ok(failed(format!("Terminal {id} is not running"))),
    };
    let screen = |snapshot: &TerminalSnapshot, text: &str| {
        let text = if text.is_empty() { "(no output)" } else { text };
        succeeded(text.to_owned(), snapshot_data(snapshot))
    };
    Ok(match args.op {
        TerminalOp::Resize => {
            if args.cols.is_none() && args.rows.is_none() {
                return Ok(failed("resize needs cols or rows"));
            }
            let now = session.snapshot();
            session.resize(args.cols.unwrap_or(now.cols), args.rows.unwrap_or(now.rows))?;
            let now = session.snapshot();
            let text = format!("Terminal {id} resized to {}x{}.", now.cols, now.rows);
            succeeded(text, snapshot_data(&now))
        }
        TerminalOp::Write => {
            let Some(input) = &args.input else {
                return Ok(failed("write needs input"));
            };
            write_and_wait(session.as_ref(), input, &context.signal).await?;
            let now = session.snapshot();
            screen(&now, utf16::tail(&now.plain_text, MAX_SCREEN_CHARS))
        }
        TerminalOp::Run => {
            let command = args.command.as_deref().unwrap_or_default();
            let settings = terminals.settings();
            let limit = args
                .timeout_ms
                .map_or(settings.command_timeout, Duration::from_millis);
            type_command(command, limit.min(MAX_WAIT), &session, context, terminals).await?
        }
        _ => {
            let now = session.snapshot();
            screen(&now, &now.plain_text)
        }
    })
}

fn open(
    id: &str,
    args: &TerminalArgs,
    context: &ToolContext,
    reach: Reach,
) -> Result<Arc<dyn TerminalSession>> {
    let terminals = context.terminals.as_ref();
    let terminals = terminals.ok_or_else(|| Error::internal("the session has no terminals"))?;
    prepare_scratch(context.scratch_dir.as_deref())?;
    let boundary = context.current_boundary();
    let mut env = session_variables(context, boundary.sandbox.as_deref(), &[]);
    env.extend(scratch_variables(context));
    let sandbox = reach.sandbox.as_deref();
    let start = TerminalStart {
        cwd: resolve_tool_path(&context.cwd, args.cwd.as_deref().unwrap_or(".")),
        title: args.title.clone(),
        env,
        sandbox: sandbox.map(|policy| Arc::new(with_scratch(policy, context))),
        cols: args.cols,
        rows: args.rows,
        ..TerminalStart::default()
    };
    let session = terminals.create(id, start)?;
    remember(&session, reach);
    Ok(session)
}

fn list(terminals: &dyn Terminals) -> ToolResult {
    let all: Vec<_> = terminals
        .list()
        .iter()
        .map(|session| session.snapshot())
        .collect();
    let line = |terminal: &TerminalSnapshot| {
        let state = if terminal.running {
            "running"
        } else {
            "exited"
        };
        format!("{}: {state} {}", terminal.id, terminal.cwd)
    };
    let lines: Vec<String> = all.iter().map(line).collect();
    let data: Vec<Value> = all.iter().map(snapshot_data).collect();
    succeeded(
        lines.join("\n"),
        json!({ "kind": "terminal", "terminals": data }),
    )
}

pub(super) fn snapshot_data(snapshot: &TerminalSnapshot) -> Value {
    json!({
        "kind": "terminal",
        "id": snapshot.id,
        "cwd": snapshot.cwd,
        "running": snapshot.running,
        "exitCode": snapshot.exit_code,
        "signal": snapshot.signal,
        "timedOut": snapshot.timed_out,
        "truncated": snapshot.truncated,
        "droppedLines": snapshot.dropped_lines,
    })
}
