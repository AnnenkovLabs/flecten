//! The folders of the linked server as this computer uses them: their runtimes and their list.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, task};
use fl_daemon_core::wire::failed_response;
use fl_daemon_core::{RuntimeHandlers, RuntimeProcess, RuntimeSpawner};
use fl_ports::{LinkedProjects, ServerProjects};
use serde_json::Value;

use super::hub_frames as frames;
use super::link_client::LinkClient;
use crate::http::lock;

/// The runtime of a folder of the server.
struct Remote {
    client: Arc<LinkClient>,
    cwd: String,
    number: u64,
    handlers: Arc<dyn RuntimeHandlers>,
}

impl RuntimeProcess for Remote {
    fn pid(&self) -> u32 {
        std::process::id()
    }

    fn send(&self, line: &str) {
        let Ok(Value::Object(command)) = fl_base::json::parse(line) else {
            return;
        };
        let id = frames::string(&command, "requestId").map(str::to_owned);
        let answer = self.client.forward(command, Some(self.cwd.clone()));
        let handlers = Arc::clone(&self.handlers);
        task::spawn(
            "link command",
            Box::pin(async move {
                match answer.await {
                    Ok(value) => handlers.line(&fl_base::json::stringify(&value)),
                    Err(error) => {
                        if let Some(id) = id {
                            let reply = failed_response(&id, &error.message);
                            handlers.line(&fl_base::json::stringify(&Value::Object(reply)));
                        }
                    }
                }
            }),
        );
    }

    fn stop(&self) -> BoxFuture<'static, ()> {
        let mut state = lock(&self.client.state);
        let ours = |(number, _): &(u64, _)| *number == self.number;
        if state.runtimes.get(&self.cwd).is_some_and(ours) {
            state.runtimes.remove(&self.cwd);
        }
        drop(state);
        self.handlers.exit(Some(0), None);
        Box::pin(async {})
    }
}

impl LinkClient {
    /// Starts runtimes of folders of the server: commands travel the link and events come back.
    pub fn spawner(self: &Arc<Self>) -> RuntimeSpawner {
        let client = Arc::clone(self);
        Arc::new(move |cwd, _, handlers| {
            let number = {
                let mut state = lock(&client.state);
                if state.socket.is_none() {
                    return Err(Error::invalid("The server is offline."));
                }
                state.next += 1;
                let number = state.next;
                let entry = (number, Arc::clone(&handlers));
                state.runtimes.insert(cwd.to_owned(), entry);
                number
            };
            Ok(Arc::new(Remote {
                client: Arc::clone(&client),
                cwd: cwd.to_owned(),
                number,
                handlers,
            }) as Arc<dyn RuntimeProcess>)
        })
    }

    /// The `ServerProjects` of this link.
    pub fn server_projects(self: &Arc<Self>) -> Arc<dyn ServerProjects> {
        Arc::new(LinkedServer(Arc::clone(self)))
    }
}

/// The folders of the linked server, for the project list of this computer.
pub(crate) struct LinkedServer(pub Arc<LinkClient>);

impl ServerProjects for LinkedServer {
    fn list(&self) -> BoxFuture<'static, Option<LinkedProjects>> {
        let client = Arc::clone(&self.0);
        Box::pin(async move {
            if !client.linked() {
                return None;
            }
            if client.online() {
                // A failed question leaves the last answer standing.
                let _ = client.list_projects().await;
            }
            Some(LinkedProjects {
                online: client.online(),
                projects: client.projects(),
            })
        })
    }
}
