//! Tool calls: when they end, and what a lost sign-in means for them.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{Abort, Error, Result, codes, prompt};
use fl_proto::mcp::McpProblemKind;
use tokio::sync::Notify;

use crate::client::OnProgress;
use crate::connection::McpConnection;
use crate::definition::McpToolDefinition;
use crate::elicitation::ELICITATION_WAIT;
use crate::problem::{MCP_FAILED, mcp_problem};
use crate::question::McpElicitationAction;

/// How one call runs.
#[derive(Clone)]
pub(crate) struct CallOptions {
    pub signal: Abort,
    /// Longest time without progress. It stands still while the person answers this server.
    pub idle: Duration,
    /// Longest time with progress, not counting the person.
    pub total: Duration,
    pub on_progress: Option<OnProgress>,
    /// `_meta` of the request.
    pub meta: Option<JsonObject>,
}

impl McpConnection {
    /// Ends `work` after `idle` without a touch, unless the person has a question of this server.
    async fn unless_idle<T>(
        &self,
        idle: Duration,
        touched: &Notify,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        tokio::pin!(work);
        loop {
            tokio::select! {
                result = &mut work => return result,
                () = touched.notified() => {}
                () = tokio::time::sleep(idle), if !self.0.broker.asks(self.id()) => {
                    return Err(Error::new(codes::TIMEOUT, "Request timed out"));
                }
            }
        }
    }

    async fn call_once(
        &self,
        name: &str,
        arguments: &JsonObject,
        options: &CallOptions,
    ) -> Result<JsonObject> {
        if self.client().is_none() {
            self.health().reconnect().await?;
        }
        let client = self.client().ok_or_else(|| {
            let error = self
                .status()
                .error
                .map(|error| format!(": {error}"))
                .unwrap_or_default();
            Error::new(
                MCP_FAILED,
                format!("MCP server {} is not connected{error}", self.id()),
            )
        })?;
        let touched = Arc::new(Notify::new());
        let (progressed, changed) = (touched.clone(), touched.clone());
        let _questions = self
            .0
            .broker
            .on_change(Arc::new(move |_| changed.notify_one()));
        let forward = options.on_progress.clone();
        let on_progress: OnProgress = Arc::new(move || {
            progressed.notify_one();
            if let Some(forward) = &forward {
                forward();
            }
        });
        let call = client.call_tool(
            name,
            arguments.clone(),
            options.meta.clone(),
            Some(on_progress),
        );
        // The idle limit is the real one; this only ends a call that nothing else would.
        let bounded = async {
            let late = |_| Error::new(codes::TIMEOUT, "Maximum total timeout exceeded");
            tokio::time::timeout(options.total + ELICITATION_WAIT, call)
                .await
                .map_err(late)?
        };
        let result = tokio::select! {
            result = self.unless_idle(options.idle, &touched, bounded) => result,
            reason = options.signal.cancelled() => Err(reason),
        };
        result.inspect_err(|error| self.call_failed(&client, error))
    }

    fn needs_sign_in(&self, error: &Error) -> bool {
        let kind = if self.is_connected() {
            Some(mcp_problem(error, &self.config(), None).kind)
        } else {
            self.status().problem.map(|problem| problem.kind)
        };
        kind == Some(McpProblemKind::SignIn)
    }

    /// Calls a tool and gives its raw result. A call that needs a sign-in waits for the person.
    pub(crate) async fn call_tool(
        &self,
        tool: &McpToolDefinition,
        arguments: &JsonObject,
        options: &CallOptions,
    ) -> Result<JsonObject> {
        let error = match self.call_once(&tool.name, arguments, options).await {
            Ok(result) => return Ok(result),
            Err(error) => error,
        };
        if !self.0.interactive || options.signal.is_aborted() || !self.needs_sign_in(&error) {
            return Err(error);
        }
        // Answered by the runtime once the person has signed in and the server is ready.
        let wait = options.signal.with_timeout(ELICITATION_WAIT);
        let answer = self
            .0
            .broker
            .sign_in(self.id(), tool.display_title(), &wait)
            .await?;
        if answer.action != McpElicitationAction::Accept {
            options.signal.check()?;
            let text =
                prompt!("mcp-sign-in-declined.md", trim).replacen("{{server}}", self.id(), 1);
            return Err(Error::new(MCP_FAILED, text));
        }
        self.call_once(&tool.name, arguments, options).await
    }
}
