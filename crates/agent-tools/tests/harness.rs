//! A host whose commands a test answers itself.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_agent_tools::{AgentHost, AgentPorts, agent_tools};
use fl_base::json::JsonObject;
use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::ToolResult;
use fl_ports::testing::tool_context;
use fl_ports::{
    Awake, CommandBus, CommandServer, DaemonLines, LinesHome, ModuleFolders, OnDrop, Reply, Shell,
    ShellRun, Subscription, Tool, ToolContext, ToolRisk,
};
use serde_json::{Value, json};

struct Nothing;

impl Shell for Nothing {
    fn run(&self, _: ShellRun, _: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async { Err(Error::invalid("no shell")) })
    }
}

impl ModuleFolders for Nothing {
    fn module_name(&self, _: &Path) -> BoxFuture<'static, Result<String>> {
        Box::pin(async { Err(Error::invalid("no modules")) })
    }
}

impl LinesHome for Nothing {
    fn at_daemon(&self, _: JsonObject, _: Abort) -> BoxFuture<'static, Result<DaemonLines>> {
        Box::pin(async { Ok(DaemonLines::NoService) })
    }

    fn at_server(&self, _: JsonObject) -> BoxFuture<'static, Result<JsonObject>> {
        Box::pin(async { Err(Error::invalid("no server")) })
    }
}

impl Awake for Nothing {
    fn hold(&self, _: Duration) -> BoxFuture<'static, Option<OnDrop>> {
        Box::pin(async { None })
    }
}

type Answer = Arc<dyn Fn(&str, &JsonObject) -> Value + Send + Sync>;

struct Server {
    answer: Answer,
    sent: Arc<Mutex<Vec<(String, JsonObject)>>>,
}

impl CommandServer for Server {
    fn command(&self, name: &str, args: JsonObject) -> BoxFuture<'static, Result<Reply>> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((name.to_owned(), args.clone()));
        let answer = (self.answer)(name, &args);
        Box::pin(async move { Ok(answer.as_object().cloned()) })
    }

    fn broadcast(&self, _: Value) {}
}

pub struct Harness {
    pub host: Arc<AgentHost>,
    pub folder: TempDir,
    sent: Arc<Mutex<Vec<(String, JsonObject)>>>,
    _attached: Option<Subscription>,
}

impl Harness {
    pub fn new(answer: impl Fn(&str, &JsonObject) -> Value + Send + Sync + 'static) -> Self {
        let host = AgentHost::new(AgentPorts {
            shell: Arc::new(Nothing),
            modules: Arc::new(Nothing),
            lines: Arc::new(Nothing),
            awake: Arc::new(Nothing),
        });
        let sent = Arc::new(Mutex::new(Vec::new()));
        let server = Server {
            answer: Arc::new(answer),
            sent: sent.clone(),
        };
        let attached = host.attach(Arc::new(server));
        Self {
            host,
            folder: temp_dir(),
            sent,
            _attached: Some(attached),
        }
    }

    /// The arguments of every call of `command`.
    pub fn sent(&self, command: &str) -> Vec<JsonObject> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(name, _)| name == command)
            .map(|(_, args)| args.clone())
            .collect()
    }

    pub fn tool(&self, name: &str) -> Arc<dyn Tool> {
        let tools = agent_tools(&self.host).expect("the tools");
        tools
            .into_iter()
            .find(|tool| tool.spec().name == name)
            .expect("a known tool")
    }

    pub fn context(&self, chat: &str) -> ToolContext {
        let mut context = tool_context(&self.folder);
        context.session_id = chat.into();
        context
    }

    /// As the loop does it: the approval reads `risk` before the tool runs.
    pub async fn run(
        &self,
        chat: &str,
        name: &str,
        args: Value,
    ) -> (Result<ToolResult>, Option<ToolRisk>) {
        self.run_in(self.context(chat), name, args).await
    }

    pub async fn run_in(
        &self,
        context: ToolContext,
        name: &str,
        args: Value,
    ) -> (Result<ToolResult>, Option<ToolRisk>) {
        let tool = self.tool(name);
        let args = tool.refine(args).expect("valid arguments");
        let risk = tool.risk(&args);
        (tool.execute(args, context).await, risk)
    }

    pub async fn output(&self, chat: &str, name: &str, args: Value) -> String {
        let result = self.run(chat, name, args).await.0.expect("a result");
        if result.ok {
            result.output
        } else {
            result.error.unwrap_or_default()
        }
    }
}

pub fn chat(id: &str, title: &str) -> Value {
    json!({
        "id": id,
        "title": title,
        "project": "p",
        "messageCount": 2,
        "lastPrompt": "",
        "createdAt": "2026-01-01T00:00:00.000Z",
        "updatedAt": "2026-01-02T00:00:00.000Z",
    })
}
