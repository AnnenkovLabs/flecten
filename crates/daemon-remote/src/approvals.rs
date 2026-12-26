//! The approvals a notification may answer by itself: allow once or deny, nothing else.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Result, json};
use fl_daemon_core::{ProblemCode, WorkspaceRegistry, refuse};
use fl_ports::CommandInput;
use fl_proto_services::remote::RemoteAnswer;
use serde_json::{Value, json};

use crate::http::lock;

const ANSWER: Duration = Duration::from_secs(30);
const KEPT: usize = 200;

/// Where an approval was asked.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    pub computer: Option<String>,
    pub cwd: String,
    pub projectless: bool,
    pub session_id: String,
}

type Key = [String; 4];

fn key_of(computer: Option<&str>, cwd: &str, session: &str, id: &str) -> Key {
    [computer.unwrap_or_default(), cwd, session, id].map(str::to_owned)
}

#[derive(Default)]
pub(crate) struct Approvals {
    offered: Mutex<Vec<(Key, Asked)>>,
}

impl Approvals {
    /// The id for the actions of the notification, or nothing when only the chat may answer.
    pub(crate) fn offer(&self, id: &str, guarded: bool, asked: Asked) -> Option<String> {
        if guarded {
            return None;
        }
        let key = key_of(asked.computer.as_deref(), &asked.cwd, &asked.session_id, id);
        let mut offered = lock(&self.offered);
        offered.retain(|(known, _)| *known != key);
        offered.push((key, asked));
        // Forgotten ones only lose their buttons: the tap then opens the chat.
        if offered.len() > KEPT {
            offered.remove(0);
        }
        Some(id.to_owned())
    }

    /// Refuses what was never offered and what is no longer open.
    pub(crate) async fn answer(
        &self,
        registry: &Arc<WorkspaceRegistry>,
        input: &RemoteAnswer,
    ) -> Result<()> {
        let key = key_of(
            input.computer.as_deref(),
            &input.project,
            &input.session_id,
            &input.approval_id,
        );
        let closed = || {
            refuse(
                409,
                ProblemCode::CommandRefused,
                "This approval is not open.",
            )
        };
        let asked = lock(&self.offered)
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, asked)| asked.clone())
            .ok_or_else(closed)?;
        let mut folder = json!({ "cwd": asked.cwd, "projectless": asked.projectless });
        if let Some(computer) = &asked.computer {
            folder["location"] = computer.as_str().into();
        }
        let command = CommandInput::parse(json!({
            "type": "approval.respond",
            "id": input.approval_id,
            "sessionId": input.session_id,
            "decision": if input.allow { "allow_once" } else { "deny" },
        }))?;
        let line = registry
            .open(folder)?
            .request(command, ANSWER, None)
            .await?;
        let reply = json::parse(&line).unwrap_or_default();
        if reply["ok"] != Value::Bool(true) {
            return Err(refuse(
                502,
                ProblemCode::RuntimeExited,
                "The answer did not land.",
            ));
        }
        lock(&self.offered).retain(|(known, _)| *known != key);
        // The runtime answers an approval that is closed or expired without a decision.
        match &reply["approval"] {
            Value::Null | Value::Bool(false) => Err(closed()),
            _ => Ok(()),
        }
    }
}
