//! The shell commands in the events of a chat, also those of its Worker and subagents, and how to
//! put an explanation back where the command came from.

use fl_base::strings::trim;
use fl_events::{Event, EventKind};
use serde_json::Value;

/// A shell command that can be explained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellCommand {
    pub call_id: String,
    pub command: String,
}

fn shell(tool: &str) -> bool {
    tool == "bash" || tool == "terminal"
}

/// The command a started call or an approval of one event is about.
pub fn extract_shell_command(event: &EventKind) -> Option<ShellCommand> {
    match event {
        EventKind::ToolStarted { call } => {
            let text = |key: &str| call.args.get(key).and_then(Value::as_str);
            let command = trim(text("command")?);
            let runs = call.name == "bash"
                || (call.name == "terminal"
                    && text("operation").or_else(|| text("op")) == Some("run"));
            (runs && !command.is_empty()).then(|| ShellCommand {
                call_id: call.id.clone(),
                command: command.to_owned(),
            })
        }
        EventKind::ApprovalRequested { approval } => {
            let call_id = approval.call_id.as_ref().filter(|id| !id.is_empty())?;
            if !shell(&approval.tool) {
                return None;
            }
            let argument = approval
                .arguments
                .iter()
                .flatten()
                .find(|argument| argument.name == "command")
                .map(|argument| trim(&argument.value))
                .filter(|value| !value.is_empty());
            let command = argument.unwrap_or_else(|| trim(&approval.target));
            (!command.is_empty()).then(|| ShellCommand {
                call_id: call_id.clone(),
                command: command.to_owned(),
            })
        }
        _ => None,
    }
}

/// The wrappers around a command: the Worker of the chat and the subagent it ran in.
#[derive(Debug, Clone, Default)]
pub(crate) struct Wrapping {
    worker: bool,
    subagent: Option<(String, String)>,
}

impl Wrapping {
    /// The event of the chat that carries `kind` the way the command came.
    pub(crate) fn wrap(&self, session_id: &str, kind: EventKind) -> Event {
        let mut event = Event::new(session_id, kind);
        if let Some((outer, id)) = &self.subagent {
            let inner = Box::new(event);
            event = Event::new(
                outer,
                EventKind::SubagentEvent {
                    id: id.clone(),
                    event: inner,
                },
            );
        }
        if self.worker {
            let inner = Box::new(event);
            event = Event::new(session_id, EventKind::WorkerEvent { event: inner });
        }
        event
    }
}

/// The command in an event of a chat, under whatever wraps it.
pub(crate) fn command_in(event: &Event) -> Option<(ShellCommand, Wrapping)> {
    let mut wrapping = Wrapping::default();
    let mut current = event;
    if let EventKind::WorkerEvent { event: inner } = &current.kind {
        wrapping.worker = true;
        current = inner;
    }
    if let EventKind::SubagentEvent { id, event: inner } = &current.kind {
        wrapping.subagent = Some((current.session_id.clone(), id.clone()));
        current = inner;
    }
    Some((extract_shell_command(&current.kind)?, wrapping))
}
