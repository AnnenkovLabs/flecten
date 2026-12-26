//! What one hook gave back, however it was reached.

use std::time::Duration;

use fl_base::Abort;
use fl_events::hooks::{HookDefinition, HookInput, HookName};
use fl_proto::hooks::{HookConfiguration, HookKind};
use serde_json::Value;

use crate::{MAX_HOOK_REQUEST_BYTES, command, http};

const MAX_RESPONSE_BYTES: usize = MAX_HOOK_REQUEST_BYTES;

#[derive(Debug)]
pub(crate) struct Captured {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    pub timed_out: bool,
    pub aborted: bool,
    pub truncated: bool,
    pub error: Option<String>,
}

impl Captured {
    fn empty() -> Self {
        Self {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: -1,
            timed_out: false,
            aborted: false,
            truncated: false,
            error: None,
        }
    }

    pub fn failed(error: impl Into<String>) -> Self {
        Self {
            error: Some(error.into()),
            ..Self::empty()
        }
    }

    pub fn aborted() -> Self {
        Self {
            aborted: true,
            ..Self::empty()
        }
    }

    /// An endpoint that answered counts as a command that succeeded.
    pub fn answered(stdout: String) -> Self {
        Self {
            stdout,
            exit_code: 0,
            ..Self::empty()
        }
    }

    pub fn timed_out() -> Self {
        Self {
            timed_out: true,
            ..Self::empty()
        }
    }

    pub fn mark_overflow(&mut self) {
        self.truncated = true;
        self.error = Some(format!("hook output exceeds {MAX_RESPONSE_BYTES} bytes"));
    }
}

/// The captured bytes of one stream, cut at the response limit.
#[derive(Default)]
pub(crate) struct Collected {
    bytes: Vec<u8>,
    pub truncated: bool,
}

impl Collected {
    /// Keeps what fits; false once something did not.
    pub fn push(&mut self, chunk: &[u8]) -> bool {
        let room = MAX_RESPONSE_BYTES - self.bytes.len();
        self.bytes
            .extend_from_slice(&chunk[..chunk.len().min(room)]);
        self.truncated |= chunk.len() > room;
        !self.truncated
    }

    pub fn text(&self) -> String {
        let text = String::from_utf8_lossy(&self.bytes);
        // Windows shells like to start their output with a byte order mark.
        text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
    }
}

pub(crate) fn timeout(hook: &HookConfiguration) -> Duration {
    Duration::from_millis(hook.timeout_ms.clamp(1, 60_000))
}

fn request(event: HookName, input: &HookInput) -> Result<String, String> {
    let mut body = serde_json::to_value(input)
        .map_err(|error| format!("hook input is not serializable: {error}"))?;
    if let Value::Object(fields) = &mut body {
        fields.insert("event".into(), event.as_str().into());
    }
    let body = body.to_string();
    if body.len() > MAX_HOOK_REQUEST_BYTES {
        return Err(format!(
            "hook request exceeds {MAX_HOOK_REQUEST_BYTES} bytes"
        ));
    }
    Ok(body)
}

pub(crate) async fn execute(
    hook: &HookDefinition,
    event: HookName,
    input: &HookInput,
    signal: &Abort,
) -> Captured {
    let body = match request(event, input) {
        Ok(body) => body,
        Err(error) => return Captured::failed(error),
    };
    let hook = &hook.configuration;
    match hook.kind {
        HookKind::Http => http::run(hook, event, body, signal).await,
        HookKind::Command => command::run(hook, event, body, &input.cwd, signal).await,
    }
}
