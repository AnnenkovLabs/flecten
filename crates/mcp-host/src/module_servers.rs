//! The servers that modules bring, with the questions, sign-ins and views of the saved ones.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{BoxFuture, Result};
use fl_config::McpServerConfig;
use fl_events::mcp_status::McpServerStatus;
use fl_mcp::{McpSessionOptions, McpSessionRuntime, ModuleMcpHost, connect_mcp_servers};
use fl_ports::{ModuleServers, ModuleServersPort, ServerInstructions, Subscription, Tool};

use crate::runtime::ExtensionRuntime;

impl ModuleMcpHost for ExtensionRuntime {
    fn options(&self) -> McpSessionOptions {
        ExtensionRuntime::options(self)
    }

    fn register_runtime(&self, runtime: McpSessionRuntime, module: &str) -> Subscription {
        self.add_module(runtime, module)
    }
}

struct Running {
    runtime: McpSessionRuntime,
    registration: Mutex<Option<Subscription>>,
}

impl ModuleServers for Running {
    fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.runtime.tools()
    }

    fn statuses(&self) -> Vec<McpServerStatus> {
        self.runtime.statuses()
    }

    fn instructions(&self) -> Vec<ServerInstructions> {
        let all = self.runtime.instructions().into_iter();
        all.map(|entry| ServerInstructions {
            server: entry.server,
            text: entry.text,
        })
        .collect()
    }

    fn close(&self) -> BoxFuture<'static, ()> {
        drop(
            self.registration
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
        self.runtime.close()
    }
}

impl ModuleServersPort for ExtensionRuntime {
    fn connect(
        &self,
        servers: Vec<(String, McpServerConfig)>,
        cwd: &Path,
        module: &str,
    ) -> BoxFuture<'static, Result<Arc<dyn ModuleServers>>> {
        let (host, cwd, module) = (self.clone(), cwd.to_owned(), module.to_owned());
        Box::pin(async move {
            let servers = servers
                .into_iter()
                .map(|(id, server)| Ok((id, serde_json::to_value(server)?)))
                .collect::<Result<_>>()?;
            let options = McpSessionOptions {
                wait: true,
                ..host.options()
            };
            let runtime = connect_mcp_servers(servers, &cwd, options).await;
            let registration = Mutex::new(Some(host.add_module(runtime.clone(), &module)));
            Ok(Arc::new(Running {
                runtime,
                registration,
            }) as Arc<dyn ModuleServers>)
        })
    }
}
