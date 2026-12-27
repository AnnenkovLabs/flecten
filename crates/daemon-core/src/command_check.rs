use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

use fl_ports::{CommandInput, SANDBOX_WAIT};
use serde_json::Value;

/// The largest command a client may send, as on the sidecar pipe.
pub const MAX_COMMAND_BYTES: usize = 4 * 1024 * 1024;

const MINUTE: Duration = Duration::from_secs(60);

/// The commands that the shell and the app agree on.
const COMMAND_TYPES: &str = include_str!("../../../shell/agent-commands.json");

fn is_known(kind: &str) -> bool {
    static KNOWN: OnceLock<HashSet<&'static str>> = OnceLock::new();
    KNOWN
        .get_or_init(|| serde_json::from_str(COMMAND_TYPES).unwrap_or_default())
        .contains(kind)
}

/// How long a command may take. A sandbox is checked out and set up before `sandboxes.create`
/// answers, and `sandboxes.apply` walks the whole repository: every hop has to wait that long.
pub fn command_timeout(kind: &str, otherwise: Duration) -> Duration {
    match kind {
        "vr.scene" | "voice.speak" => otherwise.max(Duration::from_secs(125)),
        // An environment for Python, its packages and about 400 MB of voices.
        "voice.speech.prepare" => 16 * MINUTE,
        // Installing or updating an extension downloads it.
        "browser.library" => 4 * MINUTE,
        "computers.pair" => MINUTE,
        "computers.ssh" | "computers.update" => 10 * MINUTE,
        // Both ask a runtime, on a computer that may be far away, to look through a repository.
        "computers.move" | "computers.move.look" => 3 * MINUTE,
        "chat.move.pack" => 11 * MINUTE,
        // The hooks of the project run inside a commit, and a push may take 5 min.
        "git.run" => 19 * MINUTE,
        // A commit of the editor's Git panel runs the same hooks.
        "files.git" => 11 * MINUTE,
        // A sandbox (33 min) and then `gh pr checkout` and the fetch of the base, up to 5 min each.
        "pulls.checkout" => 44 * MINUTE,
        "chat.move.land" | "chat.move.landed" | "sandboxes.apply" | "sandboxes.create"
        | "sandboxes.enter" => SANDBOX_WAIT + MINUTE,
        _ => otherwise,
    }
}

/// Why a document is not a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandIssue {
    pub message: String,
    /// Present when the caller can still be answered with a `response`.
    pub request_id: Option<String>,
}

/// The envelope rules every client meets before a command reaches a runtime: an object, a known
/// `type`, a string `requestId`. The runtime validates every field again at its own boundary; this
/// check only keeps a request from waiting on a reply that cannot come.
pub fn wire_command(value: Value) -> Result<CommandInput, CommandIssue> {
    let issue = |message: &str, request_id: Option<&str>| CommandIssue {
        message: message.to_owned(),
        request_id: request_id.map(str::to_owned),
    };
    let Value::Object(fields) = &value else {
        return Err(issue("command must be an object", None));
    };
    let request_id = match fields.get("requestId") {
        None => None,
        Some(Value::String(id)) => Some(id.as_str()),
        Some(_) => return Err(issue("requestId must be a string", None)),
    };
    let kind = match fields.get("type").and_then(Value::as_str) {
        None | Some("") => return Err(issue("command type is required", request_id)),
        Some("lines.event") => {
            return Err(issue("lines.event is for the daemon only", request_id));
        }
        Some(kind) => kind,
    };
    if !is_known(kind) {
        return Err(issue(&format!("unknown command: {kind}"), request_id));
    }
    let id = request_id.map(str::to_owned);
    CommandInput::parse(value).map_err(|error| CommandIssue {
        message: error.message,
        request_id: id,
    })
}
