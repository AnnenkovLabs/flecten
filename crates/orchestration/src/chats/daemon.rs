//! What a runtime asks its daemon about chats on other computers.

use std::path::PathBuf;
use std::time::Duration;

use fl_base::hash::{hex, random_bytes};
use fl_base::{Abort, Error, Result};
use fl_exec::sandbox::SANDBOX_WAIT;
use fl_proto_services::led::{LedEntry, LedRequest, makes_sandbox};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::deps::ChatDeps;

const CALL: Duration = Duration::from_secs(2 * 60);
/// A package of code on a slow line.
pub(crate) const LONG: Duration = Duration::from_secs(12 * 60);
/// A command that waits for a sandbox there: two hops above the runtime that sets it up.
const LED_SANDBOX: Duration = Duration::from_secs(SANDBOX_WAIT.as_secs() + 2 * 60);

/// A chat that a chat of this folder leads on another computer.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct AwayEntry {
    #[serde(flatten)]
    pub(crate) entry: LedEntry,
    pub(crate) online: bool,
}

pub(crate) fn new_package_id() -> String {
    format!("mv_{}", hex(&random_bytes::<8>()))
}

/// Reads one field of an answer.
pub(crate) fn field<T: DeserializeOwned>(mut answer: Value, name: &str) -> Result<T> {
    let value = answer.get_mut(name).map(Value::take).unwrap_or_default();
    fl_base::json::read(value)
        .map_err(|error| Error::invalid(format!("The answer has no valid {name}: {error}")))
}

impl ChatDeps {
    /// Whether the profile has a daemon.
    pub(crate) fn has_daemon(&self) -> bool {
        self.daemon.as_ref().is_some_and(|daemon| daemon.known())
    }

    /// Sends a request to the daemon, with a limit for one that may take long.
    pub(crate) async fn ask_for(
        &self,
        request: &LedRequest,
        signal: &Abort,
        limit: Duration,
    ) -> Result<Value> {
        let Some(daemon) = self.daemon.as_ref().filter(|daemon| daemon.known()) else {
            return Err(Error::internal(
                "Other computers need the Flecten daemon, and none is running for this folder.",
            ));
        };
        let body = Some(serde_json::to_value(request)?);
        let path = "/v1/computers/led".to_owned();
        daemon
            .call("POST", path, body, signal.with_timeout(limit))
            .await
    }

    pub(crate) async fn ask(&self, request: &LedRequest, signal: &Abort) -> Result<Value> {
        self.ask_for(request, signal, CALL).await
    }

    /// Sends a command to the runtime of a folder on another computer and gives its reply.
    pub(crate) async fn relay(
        &self,
        computer: &str,
        cwd: &str,
        command: Value,
        signal: &Abort,
    ) -> Result<Value> {
        let limit = if makes_sandbox(&command) {
            LED_SANDBOX
        } else {
            LONG
        };
        let (computer, cwd) = (computer.to_owned(), cwd.to_owned());
        let request = LedRequest::Command {
            computer,
            cwd,
            command,
        };
        field(self.ask_for(&request, signal, limit).await?, "reply")
    }

    /// The chats this folder leads on other computers; none without a daemon.
    pub(crate) async fn away_entries(&self, signal: &Abort) -> Result<Vec<AwayEntry>> {
        if !self.has_daemon() {
            return Ok(Vec::new());
        }
        let leader_cwd = self.cwd.to_string_lossy().into_owned();
        field(
            self.ask(&LedRequest::Entries { leader_cwd }, signal)
                .await?,
            "entries",
        )
    }

    /// Removes a package on both computers and what is left of it here.
    pub(crate) async fn clean(&self, computer: &str, id: &str, dir: PathBuf) {
        let request = LedRequest::Clean {
            computer: computer.to_owned(),
            id: id.to_owned(),
        };
        let _ = self.ask(&request, &Abort::new()).await;
        let _ = tokio::fs::remove_dir_all(dir).await;
    }
}
