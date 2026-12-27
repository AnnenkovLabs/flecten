use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::json;
use fl_base::json::JsonObject;
use fl_base::paths::{DAEMON_RELEASE_CLOSE_CODE, DAEMON_RESTART_CLOSE_CODE};
use fl_base::task;
use fl_ports::{CommandInput, Subscription};
use fl_proto_services::lines::LINES_COMMANDS;
use fl_proto_services::remote::RemoteVisibilityFrame;
use serde_json::{Value, json};

use crate::command_check::wire_command;
use crate::event_ring::RingEntry;
use crate::lines_workspace::{LinesWorkspace, empty_lines_state};
use crate::web_socket::{GOING_AWAY, OpenSocket, Socket, SocketHandler};
use crate::wire;
use crate::workspace::{Attachment, Resumption, Workspace, WorkspaceSink};
use crate::workspace_action::{Connect, DeviceConnection};

const LINES_TIMEOUT: Duration = Duration::from_secs(30);

/// Who opens a socket of a workspace.
pub(crate) struct SocketRequest {
    pub workspace: Arc<Workspace>,
    pub client_id: String,
    pub epoch: String,
    /// Cursor the client last saw, when it continues an earlier connection.
    pub after: Option<String>,
    /// Set for a paired device.
    pub connect: Option<Connect>,
    pub lines: Option<Arc<dyn LinesWorkspace>>,
}

/// The bidirectional transport of one workspace. Frames from the daemon are
/// `{"cursor":N,"message":{...}}`, or without a cursor for stream control; frames from the client are
/// `{"command":{...}}`, with `"again":true` when it does not know whether the command arrived over an
/// earlier connection.
pub(crate) fn workspace_socket(request: SocketRequest) -> OpenSocket {
    Box::new(move |socket| {
        let SocketRequest {
            workspace,
            client_id,
            epoch,
            after,
            connect,
            lines,
        } = request;
        let closer = socket.clone();
        let local = connect.is_none();
        let connection = connect.map(|connect| {
            connect(Box::new(move || {
                closer.close(GOING_AWAY, "device disconnected")
            }))
        });
        let sink = Arc::new(FrameSink {
            socket: socket.clone(),
            epoch,
        });
        let attachment = workspace.attach(&client_id, local, after.as_deref(), sink);
        Box::new(Connected {
            workspace,
            client_id,
            socket,
            lines,
            connection,
            attachment: Some(attachment),
            listening: Arc::default(),
        })
    })
}

struct FrameSink {
    socket: Socket,
    epoch: String,
}

impl WorkspaceSink for FrameSink {
    fn open(&self, start: &Resumption) {
        let hello = wire::stream_hello(&self.epoch, start.cursor, start.outcome);
        let missed = start
            .entries
            .iter()
            .map(|entry| wire::message_frame(entry.cursor, &entry.line));
        self.socket.open(
            std::iter::once(wire::control_frame(hello))
                .chain(missed)
                .collect(),
        );
    }

    fn deliver(&self, entry: &RingEntry) {
        self.socket
            .text(wire::message_frame(entry.cursor, &entry.line));
    }

    fn live(&self, line: &str, level: bool) {
        let frame = wire::live_frame(line);
        if level {
            self.socket.level(frame);
        } else {
            self.socket.text(frame);
        }
    }

    fn close(&self, restarting: bool) {
        if restarting {
            self.socket
                .close(DAEMON_RESTART_CLOSE_CODE, "service restart");
        } else {
            self.socket.close(GOING_AWAY, "workspace closed");
        }
    }
}

/// The subscription to the states of Lines, made by the first command of Lines.
#[derive(Default)]
enum Listening {
    #[default]
    NotYet,
    To(#[allow(dead_code)] Subscription),
    /// The socket is gone.
    Never,
}

struct Connected {
    workspace: Arc<Workspace>,
    client_id: String,
    socket: Socket,
    lines: Option<Arc<dyn LinesWorkspace>>,
    connection: Option<Box<dyn DeviceConnection>>,
    attachment: Option<Attachment>,
    listening: Arc<Mutex<Listening>>,
}

impl SocketHandler for Connected {
    fn text(&mut self, text: &str) {
        self.frame(json::parse(text).unwrap_or_default());
    }

    fn binary(&mut self, _: &[u8]) {
        self.frame(Value::Null);
    }

    fn heard(&mut self) {
        if let Some(connection) = &self.connection {
            connection.heard();
        }
    }

    fn closed(&mut self, code: u16) {
        *self
            .listening
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Listening::Never;
        self.connection = None;
        if let Some(attachment) = self.attachment.take() {
            attachment.detach(code == DAEMON_RELEASE_CLOSE_CODE);
        }
    }
}

impl Connected {
    fn frame(&self, mut frame: Value) {
        if let Some(connection) = &self.connection
            && frame.get("remote").is_some()
            && let Ok(visibility) = RemoteVisibilityFrame::parse(frame.clone())
        {
            return connection.visible(visibility.remote.visible);
        }
        let again = frame.get("again") == Some(&json!(true));
        let Some(command) = frame.get_mut("command").map(Value::take) else {
            let message = r#"expected a JSON text frame {"command":{...}}"#;
            return self
                .socket
                .text(wire::control_frame(wire::stream_error(message)));
        };
        let command = match wire_command(command) {
            Ok(command) => command,
            Err(issue) => {
                let answer = match &issue.request_id {
                    None => wire::invalid_input(&issue.message),
                    Some(id) => wire::failed_response(id, &issue.message),
                };
                return self.workspace.reply(&self.client_id, answer);
            }
        };
        let request_id = command
            .request_id()
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        if let Some(id) = request_id {
            // Repeated after a lost network, although the first one did arrive.
            if !self.workspace.arrives(&id) && again {
                return;
            }
            if let Some(lines) = &self.lines
                && LINES_COMMANDS.contains(&command.kind())
            {
                return self.lines_command(lines, command, id);
            }
        }
        let stream = self.attachment.as_ref().map(Attachment::stream);
        self.workspace.command(command, &self.client_id, stream);
    }

    /// The home of Lines answers its commands, whichever workspace they were sent to.
    fn lines_command(&self, lines: &Arc<dyn LinesWorkspace>, command: CommandInput, id: String) {
        let redirect = Redirect {
            workspace: Arc::clone(&self.workspace),
            client_id: self.client_id.clone(),
            lines: Arc::clone(lines),
            listening: Arc::clone(&self.listening),
        };
        if let Some(home) = lines.current() {
            return redirect.pass(&home, command, id);
        }
        // A profile that never used Lines has an empty state; asking must not open a home.
        if command.kind() == "lines.state" && lines.can_wake() {
            let mut answer = JsonObject::new();
            answer.insert("type".into(), "response".into());
            answer.insert("requestId".into(), id.into());
            answer.insert("ok".into(), true.into());
            answer.extend(empty_lines_state(lines.templates()));
            return self.workspace.reply(&self.client_id, answer);
        }
        if !lines.can_wake() {
            return self.workspace.command(command, &self.client_id, None);
        }
        let woken = lines.wake();
        task::spawn(
            "lines home",
            Box::pin(async move {
                match woken.await {
                    Some(home) => redirect.pass(&home, command, id),
                    None => redirect
                        .workspace
                        .command(command, &redirect.client_id, None),
                }
            }),
        );
    }
}

struct Redirect {
    workspace: Arc<Workspace>,
    client_id: String,
    lines: Arc<dyn LinesWorkspace>,
    listening: Arc<Mutex<Listening>>,
}

impl Redirect {
    fn pass(self, home: &Arc<Workspace>, command: CommandInput, id: String) {
        if Arc::ptr_eq(home, &self.workspace) {
            return self.workspace.command(command, &self.client_id, None);
        }
        self.listen();
        let answered = home.request(command, LINES_TIMEOUT, None);
        task::spawn(
            "lines command",
            Box::pin(async move {
                let answer = match answered.await.and_then(|line| json::parse(&line)) {
                    Ok(Value::Object(answer)) => answer,
                    Ok(_) => wire::failed_response(&id, "Lines gave no answer"),
                    Err(error) => wire::failed_response(&id, &error.message),
                };
                self.workspace.reply(&self.client_id, answer);
            }),
        );
    }

    /// From its first command on, the client also gets every new state of Lines.
    fn listen(&self) {
        let mut listening = self
            .listening
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if matches!(*listening, Listening::NotYet) {
            let (workspace, client_id) = (Arc::clone(&self.workspace), self.client_id.clone());
            *listening = Listening::To(self.lines.listen(Arc::new(move |state| {
                workspace.reply(&client_id, state.clone());
            })));
        }
    }
}
