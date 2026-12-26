//! What only the daemon of the profile knows: the linked server, its projects and the home of Lines.

use std::path::PathBuf;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::paths::read_daemon_record;
use fl_base::{Abort, BoxFuture, Error, Result, abortable};
use fl_daemon_core::{DaemonClient, ProfileDaemon};
use fl_ports::{DaemonLines, DaemonLink, LinesHome, LinkedProjects};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::profile::profile;

const TIMEOUT: Duration = Duration::from_secs(130);
const LIST_TIMEOUT: Duration = Duration::from_secs(20);
const REFUSED: &str = "The server refused the command.";

/// The daemon of this profile. Its record is read at every call.
#[derive(Clone)]
pub(crate) struct ServerLink {
    profile: Option<PathBuf>,
}

/// `command` without what belongs to the way it came.
pub(crate) fn plain(mut command: JsonObject) -> JsonObject {
    for key in ["requestId", "clientId"] {
        command.shift_remove(key);
    }
    command
}

#[derive(Deserialize)]
struct LinkList {
    linked: bool,
    online: bool,
    projects: Vec<JsonObject>,
}

impl ServerLink {
    pub fn of_process() -> Self {
        Self { profile: profile() }
    }

    async fn call(
        &self,
        method: &'static str,
        path: &str,
        body: Option<Value>,
        limit: Duration,
    ) -> Result<Value> {
        let Some(profile) = self.profile.clone() else {
            return Err(Error::invalid("The daemon is not running."));
        };
        ProfileDaemon::new(profile)
            .call(method, path.to_owned(), body, Abort::timeout(limit))
            .await
    }

    /// Asks the daemon.
    pub async fn daemon(
        &self,
        method: &'static str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        self.call(method, path, body, TIMEOUT).await
    }

    /// Runs a command at the server: here when this daemon is the server, over the link otherwise.
    pub async fn at_server(&self, command: JsonObject) -> Result<Value> {
        let body = json!({ "command": command });
        let answer = self
            .daemon("POST", "/v1/server/command", Some(body))
            .await?;
        match answer {
            Value::Object(mut fields) => Ok(fields.remove("value").unwrap_or_default()),
            _ => Err(Error::internal(
                "The daemon gave an answer without a value.",
            )),
        }
    }

    /// The server's folders as the daemon last listed them; none when it is not linked. Without
    /// the link the list still shows the folders of this computer.
    pub async fn linked_projects(&self) -> Option<LinkedProjects> {
        let answer = self
            .call("GET", "/v1/link/projects", None, LIST_TIMEOUT)
            .await;
        let list: LinkList = fl_base::json::from_value(answer.ok()?).ok()?;
        let is_entry = |project: &JsonObject| {
            matches!(
                project.get("projectRoot"),
                Some(Value::String(_) | Value::Null)
            )
        };
        (list.linked && list.projects.iter().all(is_entry)).then_some(LinkedProjects {
            online: list.online,
            projects: list.projects,
        })
    }
}

impl LinesHome for ServerLink {
    fn at_daemon(
        &self,
        command: JsonObject,
        signal: Abort,
    ) -> BoxFuture<'static, Result<DaemonLines>> {
        let record = self.profile.as_deref().and_then(read_daemon_record);
        let ask = async move {
            let Some(record) = record else {
                return Ok(DaemonLines::NoService);
            };
            let client = DaemonClient::new(&record.url, &record.token);
            let workspaces = client.workspaces().await?;
            let Some(home) = workspaces.iter().find(|workspace| workspace.lines) else {
                return Ok(DaemonLines::NoHome);
            };
            Ok(DaemonLines::Answer(client.send(&home.id, command).await?))
        };
        abortable(Box::pin(ask), &signal)
    }

    fn at_server(&self, command: JsonObject) -> BoxFuture<'static, Result<JsonObject>> {
        let link = self.clone();
        Box::pin(async move {
            let Value::Object(mut answer) = link.at_server(plain(command)).await? else {
                return Err(Error::internal(REFUSED));
            };
            for key in ["type", "requestId"] {
                answer.shift_remove(key);
            }
            let (ok, error) = (answer.shift_remove("ok"), answer.shift_remove("error"));
            if ok == Some(Value::Bool(true)) {
                return Ok(answer);
            }
            let error = error.as_ref().and_then(Value::as_str).unwrap_or(REFUSED);
            Err(Error::invalid(error))
        })
    }
}
