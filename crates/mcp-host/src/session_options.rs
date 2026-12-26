//! What the runtime hands to the servers and sessions that start in a workspace.

use std::collections::BTreeMap;
use std::sync::Arc;

use fl_config::McpHttpServerConfig;
use fl_mcp::{McpSessionOptions, McpSessionRuntime};
use fl_ports::{ConnectorTrouble, TakeAppContexts};
use fl_proto::mcp::McpServerState;

use crate::runtime::ExtensionRuntime;

impl ExtensionRuntime {
    /// How the servers of this workspace start.
    pub fn options(&self) -> McpSessionOptions {
        let (tokens, changed) = (Arc::downgrade(&self.0), Arc::downgrade(&self.0));
        let lines = std::env::var("FLECTEN_LINES").is_ok_and(|value| value == "1");
        McpSessionOptions {
            elicitation: Some(self.0.elicitation.clone()),
            token_provider_for: Some(Arc::new(move |id: &str, server: &McpHttpServerConfig| {
                let client = Self::upgrade(&tokens)?.oauth(id, server)?;
                Some(Arc::new(client) as _)
            })),
            wait: false,
            on_change: Some(Arc::new(move || {
                if let Some(runtime) = Self::upgrade(&changed) {
                    runtime.changed();
                }
            })),
            interactive: !self.0.headless && !lines,
        }
    }

    /// Hands the texts of widgets to the next run of a session.
    pub fn take_app_contexts(&self) -> TakeAppContexts {
        let weak = Arc::downgrade(&self.0);
        Arc::new(move |session: &str| {
            Self::upgrade(&weak).map_or_else(Vec::new, |runtime| runtime.0.contexts.take(session))
        })
    }

    /// Servers the model cannot use because of a problem.
    pub fn connector_trouble(&self) -> ConnectorTrouble {
        let weak = Arc::downgrade(&self.0);
        Arc::new(move || {
            let mut off = BTreeMap::new();
            let sessions = Self::upgrade(&weak)
                .map(|runtime| runtime.sessions())
                .unwrap_or_default();
            for status in sessions.iter().flat_map(McpSessionRuntime::statuses) {
                let usable = matches!(status.state, McpServerState::Ready | McpServerState::Closed);
                if let Some(problem) = status.problem
                    && !usable
                {
                    off.insert(status.id, problem.kind);
                }
            }
            off
        })
    }
}
