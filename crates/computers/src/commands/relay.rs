//! Commands passed on: to the link of this computer, and to the other one.

use super::*;

impl Computers {
    /// The link to the server belongs to this computer, so a local folder runs those commands.
    pub(super) async fn relay(&self, command: CommandInput, request_id: &str) -> JsonObject {
        let relayed = async {
            let cwd = self.hub.options.profile.join("projectless");
            tokio::fs::create_dir_all(&cwd).await?;
            let registry = (self.hub.options.registry)()?;
            let workspace = registry.open(json!({ "cwd": cwd, "projectless": true }))?;
            let mut fields = object(command.to_value());
            let id = if request_id.is_empty() {
                fl_base::hash::uuid()
            } else {
                request_id.to_owned()
            };
            fields.insert("requestId".into(), id.into());
            let limit = command_timeout(command.kind(), RELAYED);
            let command = CommandInput::parse(Value::Object(fields))?;
            let reply = workspace.request(command, limit, None).await?;
            Ok::<_, Error>(object(serde_json::from_str(&reply)?))
        };
        match relayed.await {
            Ok(mut reply) => {
                reply.insert("requestId".into(), request_id.into());
                reply
            }
            Err(error) => wire::failed_response(request_id, &error.message),
        }
    }

    pub(super) async fn peer(&self, id: &str, call: Call) -> Result<Value> {
        let reply = self.connection(id)?.call(call).await?;
        if reply.ok() {
            return reply.json().await;
        }
        let status = reply.status();
        let problem = reply
            .json()
            .await
            .ok()
            .and_then(|value| Problem::parse(value).ok());
        Err(command_refused(match problem {
            Some(problem) => problem.detail,
            None => format!("The computer answered {status}."),
        }))
    }
}
