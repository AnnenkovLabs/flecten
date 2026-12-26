//! A command typed into a terminal, from its first letter to the report about it.

use std::sync::Arc;
use std::time::Duration;

use fl_base::hash::uuid;
use fl_base::{Abort, Error, Result, utf16};
use fl_events::ToolResult;
use fl_exec::{CommandReport, command_completion, command_with_completion, format_command_report};
use fl_ports::{CloseTerminal, TerminalSession, TerminalWatchEnd, Terminals, ToolContext};
use serde_json::json;
use tokio::time::Instant;

use super::run::snapshot_data;
use super::stream::TerminalStream;
use super::wait::{Typed, Waited, plain, without_mark};
use crate::support::{succeeded, with_data};

const MAX_DATA_CHARS: usize = 50_000;

/// Tells the watchdog that the command is over, also when the call ends early.
struct Watch(Option<Box<dyn FnOnce(TerminalWatchEnd) + Send + Sync>>);

impl Watch {
    fn end(&mut self, end: TerminalWatchEnd) {
        if let Some(tell) = self.0.take() {
            tell(end);
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.end(TerminalWatchEnd::Finished);
    }
}

fn is_open(terminals: &dyn Terminals, session: &Arc<dyn TerminalSession>) -> bool {
    let open = terminals.get(session.id());
    open.is_some_and(|open| Arc::ptr_eq(&open, session))
}

fn watch(
    session: &Arc<dyn TerminalSession>,
    context: &ToolContext,
    terminals: &Arc<dyn Terminals>,
    interrupt: &Abort,
) -> Watch {
    let close: CloseTerminal = {
        let (session, terminals) = (session.clone(), terminals.clone());
        let interrupt = interrupt.clone();
        Arc::new(move || {
            let (session, terminals) = (session.clone(), terminals.clone());
            let interrupt = interrupt.clone();
            Box::pin(async move {
                if !is_open(terminals.as_ref(), &session) {
                    return Err(Error::invalid("Terminal has changed"));
                }
                interrupt.cancel();
                terminals.close(session.id()).await;
                Ok(())
            })
        })
    };
    let watch = context.watch_terminal.as_ref();
    Watch(watch.map(|watch| watch(session.clone(), close)))
}

/// Runs `command` in an open terminal and waits up to `limit`. After that it runs on.
pub(super) async fn type_command(
    command: &str,
    limit: Duration,
    session: &Arc<dyn TerminalSession>,
    context: &ToolContext,
    terminals: &Arc<dyn Terminals>,
) -> Result<ToolResult> {
    let id = session.id();
    let marker = format!("__FLECTEN_DONE_{}__", uuid().replace('-', ""));
    let typed = Typed {
        session: session.as_ref(),
        marker: &marker,
        cursor: session.output_cursor(),
    };
    let started = Instant::now();
    let stream = TerminalStream::start(session.as_ref(), context);
    // A child of the call, so that both the call and the watchdog end the wait.
    let interrupt = context.signal.child();
    let mut watch = watch(session, context, terminals, &interrupt);
    session.write(&command_with_completion(
        command,
        session.shell_path(),
        &marker,
    ))?;
    let waited = typed.wait(limit, &interrupt).await;
    if let Some(stream) = stream {
        stream.finish();
    }
    let aborted = interrupt.is_aborted();
    if aborted && is_open(terminals.as_ref(), session) {
        terminals.close(id).await;
    }
    let took = started.elapsed().as_millis() as u64;
    let now = session.snapshot();
    let output = plain(&typed.output());
    let end = command_completion(&output, &marker);
    let text = without_mark(&output, end.as_ref());
    let marked = end
        .or_else(|| command_completion(&now.plain_text, &marker))
        .map(|end| end.exit_code);
    let unmarked = now.exit_code.filter(|_| !now.running).map(i64::from);
    let exit_code = marked.or(unmarked);
    let waits = waited == Waited::Input && !aborted && marked.is_none();
    let timed_out = !aborted && !waits && marked.is_none() && now.running;
    watch.end(if waits {
        TerminalWatchEnd::WaitingInput
    } else if timed_out {
        TerminalWatchEnd::Timeout
    } else {
        TerminalWatchEnd::Finished
    });
    let mut report = format_command_report(&CommandReport {
        exit_code,
        signal: now.signal.as_deref(),
        stdout: &text,
        stderr: "",
        truncated: now.truncated,
        timed_out,
    });
    if waits {
        report += &format!(
            "\n\nWaiting for input: the command is blocked reading the terminal. Send input with op \"write\" and id \"{id}\", or stop it with op \"kill\"."
        );
    }
    let error = if aborted {
        Some(format!("Terminal {id} aborted; process tree stopped"))
    } else if !now.running && exit_code.is_none() {
        Some(format!(
            "Terminal {id} exited before reporting command completion"
        ))
    } else {
        let failure = exit_code.filter(|&code| code != 0);
        failure.map(|code| format!("Command exited with code {code}"))
    };
    let mut result = succeeded(report, snapshot_data(&now));
    for (key, value) in [
        ("exitCode", json!(exit_code)),
        ("durationMs", json!(took)),
        ("timedOut", json!(timed_out)),
        ("waitingForInput", json!(waits)),
        ("aborted", json!(aborted)),
        ("command", json!(command)),
        ("output", json!(utf16::head(&text, MAX_DATA_CHARS))),
    ] {
        result = with_data(result, key, value);
    }
    Ok(ToolResult {
        ok: error.is_none(),
        error,
        ..result
    })
}
