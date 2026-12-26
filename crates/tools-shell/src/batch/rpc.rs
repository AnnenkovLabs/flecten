//! What a script can call: the tools of its session and the scripts it saved.

use std::sync::{Arc, Mutex, PoisonError};

use fl_base::json::stringify;
use fl_base::{Error, Result, strings};
use fl_events::ToolResult;
use fl_ports::{Tool, ToolContext};
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio::time::Instant;

use super::exchange::Call;
use super::runner::RPC_PREFIX;
use super::scratch::ScratchTools;
use crate::support::text;

/// Calls that run at once. A script can start thousands with one `Promise.all`.
const MAX_CONCURRENT: usize = 32;

/// Tools that belong to the turn of the model and not to a script.
const BLOCKED: [&str; 6] = [
    "batch_exec",
    "done",
    "ask",
    "tool_search",
    "context",
    "criterion",
];

/// Answers the calls of one script.
pub(super) struct Rpc {
    /// The context of the inner calls. Its signal stops with the script.
    context: ToolContext,
    fallback: Arc<[Arc<dyn Tool>]>,
    scratch: ScratchTools,
    deadline: Instant,
    places: Semaphore,
    edited: Mutex<Vec<String>>,
}

impl Rpc {
    pub fn new(
        context: ToolContext,
        fallback: Arc<[Arc<dyn Tool>]>,
        scratch: ScratchTools,
        deadline: Instant,
    ) -> Self {
        Self {
            context,
            fallback,
            scratch,
            deadline,
            places: Semaphore::new(MAX_CONCURRENT),
            edited: Mutex::default(),
        }
    }

    /// The files that the calls changed, in the order of the changes.
    pub fn edited(&self) -> Vec<String> {
        self.edited
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Runs a call and gives the line that answers it.
    pub async fn answer(&self, call: Call) -> String {
        let Call { id, method, params } = call;
        let answer = match self.run(&method, params).await {
            Ok(result) => json!({ "id": id, "ok": true, "result": result }),
            Err(error) => json!({ "id": id, "ok": false, "error": error.message }),
        };
        format!("{RPC_PREFIX}{}\n", stringify(&answer))
    }

    async fn run(&self, method: &str, params: Value) -> Result<Value> {
        let _place = self.places.acquire().await;
        if self.context.signal.is_aborted() {
            return Err(Error::invalid("batch_exec aborted"));
        }
        if self.fallback(method).is_some() {
            let tool = self.tool(method).ok_or_else(|| {
                Error::invalid(format!(
                    "Inner tool '{method}' is unavailable in this session."
                ))
            })?;
            return self.call(method, tool, params).await;
        }
        let needs = |usage: &str| Error::invalid(format!("{method} requires {usage}."));
        match method {
            "callTool" => {
                let name = text(&params, "name");
                let name = name.ok_or_else(|| needs("(name: string, args?: object)"))?;
                let name = strings::trim(name);
                if BLOCKED.contains(&name) {
                    return Err(Error::invalid(format!(
                        "Tool '{name}' cannot be called recursively inside batch_exec."
                    )));
                }
                let tool = self.tool(name).ok_or_else(|| {
                    Error::invalid(format!("Tool '{name}' is not available in this session."))
                })?;
                let args = params.get("args").filter(|args| !args.is_null());
                let args = args.cloned().unwrap_or_else(|| json!({}));
                let name = tool.spec().name.clone();
                self.call(&name, tool, args).await
            }
            "listTools" => Ok(json!(self.names())),
            "saveScratchTool" => {
                let (Some(name), Some(code)) = (text(&params, "name"), text(&params, "code"))
                else {
                    return Err(needs("(name: string, code: string)"));
                };
                self.scratch.save(name, code).await
            }
            "listScratchTools" => self.scratch.list().await,
            "runScratchTool" => {
                let name = text(&params, "name");
                let name = name.ok_or_else(|| needs("(name: string, args?: unknown)"))?;
                let args = params.get("args").unwrap_or(&Value::Null);
                self.scratch
                    .run(name, args, &self.context, self.deadline)
                    .await
            }
            _ => Err(Error::invalid(format!("Unknown RPC method: {method}"))),
        }
    }

    fn fallback(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.fallback
            .iter()
            .find(|tool| tool.spec().name == name)
            .cloned()
    }

    /// The tool as the session has it, else the one that every script gets.
    fn tool(&self, name: &str) -> Option<Arc<dyn Tool>> {
        let session = self.context.tools.as_ref();
        session
            .and_then(|tools| tools.resolve(name))
            .or_else(|| self.fallback(name))
    }

    fn names(&self) -> Vec<String> {
        let own = || {
            self.fallback
                .iter()
                .map(|tool| tool.spec().name.clone())
                .collect()
        };
        let session = self.context.tools.as_ref();
        let mut names = session.map_or_else(own, |tools| tools.names());
        names.retain(|name| !BLOCKED.contains(&name.as_str()));
        names.sort();
        names
    }

    async fn call(&self, name: &str, tool: Arc<dyn Tool>, params: Value) -> Result<Value> {
        let Some(tools) = &self.context.tools else {
            return Err(Error::invalid(format!(
                "Inner tool '{name}' unavailable: invokeTool is not configured."
            )));
        };
        let result = tools
            .invoke(tool, params.clone(), self.context.clone())
            .await;
        if let Some(progress) = &self.context.progress {
            progress.alive();
        }
        if !result.ok {
            let error = result
                .error
                .unwrap_or_else(|| format!("Tool '{name}' failed."));
            return Err(Error::invalid(error));
        }
        self.record(name, &params, &result);
        let mut answer = json!({ "ok": true, "output": result.output });
        if let Some(data) = result.data {
            answer["data"] = data;
        }
        if let Some(notice) = result.notice.filter(|notice| !notice.is_empty()) {
            answer["notice"] = json!(notice);
        }
        Ok(answer)
    }

    fn record(&self, name: &str, params: &Value, result: &ToolResult) {
        let data = result.data.as_ref().unwrap_or(&Value::Null);
        let paths: Vec<&str> = match name {
            "edit" | "write" | "notebook_edit" => text(data, "path")
                .or_else(|| text(params, "path"))
                .into_iter()
                .collect(),
            "apply_patch" => {
                let files = data.get("files").and_then(Value::as_array);
                files
                    .into_iter()
                    .flatten()
                    .filter_map(|file| text(file, "path"))
                    .collect()
            }
            _ => return,
        };
        let mut edited = self.edited.lock().unwrap_or_else(PoisonError::into_inner);
        for path in paths {
            if !edited.iter().any(|known| known == path) {
                edited.push(path.to_owned());
            }
        }
    }
}
