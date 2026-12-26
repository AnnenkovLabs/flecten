//! Every message the daemon itself puts on the wire, next to the ones it relays from a runtime.
//! `docs/PROTOCOL.md` lists them under "Service messages" and "Errors".

use fl_base::json::{JsonObject, stringify};
use fl_base::paths::{DAEMON_NAME, DAEMON_PROTOCOL_VERSION, format_cursor};
use fl_base::redact::redact;
use fl_proto::str_enum;
use fl_proto_services::computers::{ComputerStep, ComputersState};
use fl_proto_services::flamewake::{FlamewakeStatus, FlamewakeTell};
use fl_proto_services::moves::Move;
use fl_proto_services::server::ServerLinkState;
use serde_json::{Value, json};

str_enum!(
    /// Why a stream cannot continue where the client stopped.
    ResumeFailure {
        InvalidCursor = "invalid_cursor",
        EpochChanged = "epoch_changed",
        CursorExpired = "cursor_expired",
    }
);

/// Whether a stream continues an earlier one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeOutcome {
    Resumed,
    /// A new stream, with the reason when the client asked to continue.
    Fresh(Option<ResumeFailure>),
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

/// `{type, ...state}`.
fn with_state(kind: &str, state: Value) -> JsonObject {
    let mut message = object(json!({ "type": kind }));
    message.extend(object(state));
    message
}

/// A runtime stopped without being asked to; the next command starts it again.
pub fn agent_exit(code: Option<i32>, signal: Option<&str>, message: Option<&str>) -> JsonObject {
    let mut exit = object(json!({ "type": "agent.exit", "code": code }));
    if let Some(signal) = signal.filter(|signal| !signal.is_empty()) {
        exit.insert("signal".into(), signal.into());
    }
    if let Some(message) = message.filter(|message| !message.is_empty()) {
        exit.insert("message".into(), redact(message).into());
    }
    exit
}

/// The daemon no longer starts the runtime by itself. Only observers get it.
pub fn runtime_exhausted() -> JsonObject {
    object(json!({ "type": "runtime.exhausted" }))
}

/// A runtime wrote something that is not a message.
pub fn protocol_error() -> JsonObject {
    object(json!({ "type": "error", "code": "protocol", "message": "agent sent invalid JSON" }))
}

/// A command without an id that was not accepted.
pub fn invalid_input(message: &str) -> JsonObject {
    object(json!({ "type": "error", "code": "invalid_input", "message": message }))
}

/// The answer to a command that failed.
pub fn failed_response(request_id: &str, error: &str) -> JsonObject {
    object(json!({
        "type": "response", "requestId": request_id, "ok": false, "error": redact(error),
    }))
}

/// Opens every stream: where it starts and whether it continues an earlier one.
pub fn stream_hello(epoch: &str, cursor: u64, outcome: ResumeOutcome) -> JsonObject {
    let mut hello = object(json!({
        "type": "stream.hello",
        "protocolVersion": DAEMON_PROTOCOL_VERSION,
        "epoch": epoch,
        "cursor": cursor,
        "resumed": outcome == ResumeOutcome::Resumed,
    }));
    if let ResumeOutcome::Fresh(Some(reason)) = outcome {
        hello.insert("reason".into(), reason.as_str().into());
    }
    hello
}

/// The other computer does not open the folder; its runtime here ends.
pub fn computer_folder(message: &str) -> JsonObject {
    object(json!({ "type": "error", "code": "computer_folder", "message": redact(message) }))
}

/// The added computers changed.
pub fn computers_changed(state: &ComputersState) -> JsonObject {
    with_state("computers.changed", json!(state))
}

/// How far the set-up of a computer over SSH is.
pub fn computers_step(host: &str, step: ComputerStep) -> JsonObject {
    object(json!({ "type": "computers.step", "host": host, "step": step }))
}

/// The moves of chats between computers changed.
pub fn moves_changed(moves: &[Move]) -> JsonObject {
    object(json!({ "type": "computers.moves.changed", "moves": moves }))
}

/// Flamewake changed.
pub fn flamewake_changed(state: &FlamewakeStatus) -> JsonObject {
    with_state("flamewake.changed", json!(state))
}

/// Flamewake tells a chat something.
pub fn flamewake_tell(tell: &FlamewakeTell) -> JsonObject {
    object(json!({ "type": "flamewake.tell", "tell": tell }))
}

/// The link of this computer to its server changed; sent to every open workspace.
pub fn link_changed(state: &ServerLinkState) -> JsonObject {
    object(json!({ "type": "link.changed", "state": state }))
}

/// A frame the daemon could not read; the connection stays open.
pub fn stream_error(message: &str) -> JsonObject {
    object(json!({ "type": "stream.error", "code": "invalid_frame", "message": message }))
}

/// The one line `host start` prints on stdout once it listens. It carries no secret.
pub fn daemon_ready(url: &str, profile: &str) -> JsonObject {
    object(json!({
        "type": "daemon.ready",
        "name": DAEMON_NAME,
        "pid": std::process::id(),
        "url": url,
        "profile": profile,
    }))
}

/// One line of JSON.
pub fn line(message: JsonObject) -> String {
    stringify(&Value::Object(message))
}

/// WebSocket frame of a relayed message: the runtime line is embedded without re-encoding.
pub fn message_frame(cursor: u64, line: &str) -> String {
    format!(r#"{{"cursor":{cursor},"message":{line}}}"#)
}

/// WebSocket frame of a message that has no place in the replay ring.
pub fn control_frame(message: JsonObject) -> String {
    live_frame(&line(message))
}

/// `control_frame` of a message that already is a line.
pub fn live_frame(line: &str) -> String {
    format!(r#"{{"message":{line}}}"#)
}

/// Server-sent event of a relayed message; its id is the cursor a reconnect resumes from.
pub fn sse_message(epoch: &str, cursor: u64, line: &str) -> String {
    format!("id: {}\n{}", format_cursor(epoch, cursor), sse_live(line))
}

/// Server-sent event without a place in the replay ring.
pub fn sse_live(line: &str) -> String {
    format!("event: message\ndata: {line}\n\n")
}
