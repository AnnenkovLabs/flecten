use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fl_base::process::{Liveness, liveness};
use fl_base::testing::{TempDir, temp_dir};
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_exec::{SandboxKind, TerminalManager, default_terminal_settings, detect_sandbox};
use fl_policy::{WorkspacePolicy, WorkspacePolicyOptions};
use fl_ports::testing::{FakeTool, tool_context};
use fl_ports::{
    IgnoredFiles, NestedTools, OsSandbox, ShellCheckpointLimits, ShellCheckpointRequest,
    ShellCheckpointStep, ShellCheckpointSummary, ShellCheckpoints, TerminalSettings, Terminals,
    Tool, ToolContext, ToolProgress,
};
use fl_proto::image_generation::ImageProgress;
use serde_json::Value;

/// Long enough for a busy machine; a test that passes never waits for it.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// A folder with a session in it.
pub struct Place {
    pub dir: TempDir,
    pub context: ToolContext,
}

pub fn place() -> Place {
    place_with(|_| {})
}

pub fn place_with(change: impl FnOnce(&mut TerminalSettings)) -> Place {
    let dir = temp_dir();
    let mut settings = default_terminal_settings();
    settings.job_wait = PATIENCE;
    change(&mut settings);
    let mut context = tool_context(&dir);
    context.terminals = Some(Arc::new(TerminalManager::new(settings)));
    context.scratch_dir = Some(dir.join("scratch").into());
    Place { dir, context }
}

impl Place {
    pub fn terminals(&self) -> &Arc<dyn Terminals> {
        self.context.terminals.as_ref().expect("terminals")
    }

    pub async fn call(&self, tool: &Arc<dyn Tool>, args: Value) -> ToolResult {
        call(tool, args, &self.context).await
    }

    /// Lets commands see only the listed variables of this process.
    pub fn allow(&mut self, names: &[&str]) {
        let policy = WorkspacePolicy::new(WorkspacePolicyOptions {
            workspace_root: self.dir.to_path_buf(),
            env_allowlist: names.iter().map(|&name| name.to_owned()).collect(),
            ..WorkspacePolicyOptions::default()
        });
        self.context.boundary.sandbox = Some(Arc::new(policy));
    }

    /// Confines commands to the folder; false where the system cannot.
    pub fn confine(&mut self) -> bool {
        if detect_sandbox().kind == SandboxKind::None {
            eprintln!("skipped: this system cannot confine a process");
            return false;
        }
        self.context.boundary.os_sandbox = Some(Arc::new(OsSandbox {
            enabled: true,
            workspace_root: self.dir.to_path_buf(),
            writable_paths: vec![self.dir.to_path_buf()],
            env_allowlist: vec!["PATH".to_owned(), "HOME".to_owned()],
            ..OsSandbox::default()
        }));
        true
    }
}

pub async fn call(tool: &Arc<dyn Tool>, args: Value, context: &ToolContext) -> ToolResult {
    let run = tool.execute(args, context.clone());
    let result = tokio::time::timeout(PATIENCE, run).await;
    result.expect("the call ends").expect("the call answers")
}

pub fn data<'a>(result: &'a ToolResult, key: &str) -> &'a Value {
    let data = result.data.as_ref().and_then(|data| data.get(key));
    data.unwrap_or(&Value::Null)
}

/// Runs the tools of a call at once, without permissions and logs.
pub struct Direct(pub Vec<Arc<dyn Tool>>);

impl NestedTools for Direct {
    fn resolve(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.0.iter().find(|tool| tool.spec().name == name).cloned()
    }

    fn names(&self) -> Vec<String> {
        self.0.iter().map(|tool| tool.spec().name.clone()).collect()
    }

    fn invoke(
        &self,
        tool: Arc<dyn Tool>,
        args: Value,
        context: ToolContext,
    ) -> BoxFuture<'static, ToolResult> {
        Box::pin(async move {
            tool.execute(args, context)
                .await
                .unwrap_or_else(|error| ToolResult {
                    error: Some(error.message),
                    ..ToolResult::default()
                })
        })
    }
}

/// A tool whose answer depends on its arguments.
pub fn answering(
    name: &str,
    answer: impl Fn(Value, ToolContext) -> BoxFuture<'static, Result<ToolResult>>
    + Send
    + Sync
    + 'static,
) -> Arc<dyn Tool> {
    let mut tool = FakeTool::new(name, "");
    tool.answer = Arc::new(answer);
    Arc::new(tool)
}

/// Keeps what a call shows on its card.
#[derive(Default)]
pub struct Card(pub Mutex<String>);

impl ToolProgress for Card {
    fn output(&self, text: &str) {
        self.0.lock().unwrap().push_str(text);
    }

    fn image(&self, _image: ImageProgress) {}

    fn alive(&self) {}
}

/// Snapshots that only write down what they were asked for.
#[derive(Default)]
pub struct Snapshots(pub Arc<Mutex<Vec<ShellCheckpointRequest>>>);

impl ShellCheckpoints for Snapshots {
    fn limits(&self) -> ShellCheckpointLimits {
        ShellCheckpointLimits::default()
    }

    fn begin(
        &self,
        request: ShellCheckpointRequest,
    ) -> BoxFuture<'_, Result<Box<dyn ShellCheckpointStep>>> {
        self.0.lock().unwrap().push(request);
        Box::pin(async { Ok(Box::new(Step) as Box<dyn ShellCheckpointStep>) })
    }

    fn ignored<'a>(&'a self, _paths: &'a [String]) -> BoxFuture<'a, Result<IgnoredFiles>> {
        Box::pin(async { Ok(IgnoredFiles::default()) })
    }

    fn status(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { None })
    }
}

struct Step;

impl ShellCheckpointStep for Step {
    fn finish(self: Box<Self>) -> BoxFuture<'static, ShellCheckpointSummary> {
        Box::pin(async {
            ShellCheckpointSummary {
                id: Some("cp-1".to_owned()),
                files: 2,
                ..ShellCheckpointSummary::default()
            }
        })
    }
}

pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The number a command wrote to `path`.
pub async fn pid_in(path: &Path) -> u32 {
    let read = || std::fs::read_to_string(path).ok()?.trim().parse().ok();
    until("the id of a process", || read().is_some()).await;
    read().expect("an id")
}

pub async fn until_dead(pid: u32) {
    until("the end of a process", || {
        liveness(pid, None) == Liveness::Dead
    })
    .await;
}
