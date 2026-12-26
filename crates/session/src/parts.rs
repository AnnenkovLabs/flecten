//! What the app puts into a session from the crates above it.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_agent_context::LoopOptions;
use fl_base::{BoxFuture, Result};
use fl_events::hooks::{HookDefinitions, HookRun};
use fl_events::{ToolCall, ToolResult};
use fl_ports::{
    FileDiagnostics, HookRunner, LoopResult, ReadTracker, StartLanguage, TerminalSettings,
    Terminals, Tool, ToolCalls, ToolContext,
};
use fl_prompt::goal::{GoalState, RetryPolicy};

/// One pass of the agent loop.
#[derive(Clone)]
pub struct AgentRun {
    pub prompt: String,
    pub options: LoopOptions,
    /// The goal of the run; a new pass goes on with it.
    pub goal: Arc<Mutex<GoalState>>,
    /// The retry state of the chat, kept from run to run.
    pub retry: Arc<Mutex<RetryPolicy>>,
}

/// Runs the agent loop.
pub type RunAgent = Arc<dyn Fn(AgentRun) -> BoxFuture<'static, Result<LoopResult>> + Send + Sync>;

/// Reads the hooks in force now.
pub type HookSourceNow = Arc<dyn Fn() -> Arc<HookDefinitions> + Send + Sync>;

/// Makes a runner over hooks; the second argument hears of those that ran in the background.
pub type StartHooks = Arc<
    dyn Fn(HookSourceNow, Arc<dyn Fn(HookRun) + Send + Sync>) -> Arc<dyn HookRunner> + Send + Sync,
>;

/// One call from the surface of a module.
#[derive(Clone)]
pub struct SurfaceCall {
    pub call: ToolCall,
    /// The only tool the call may use.
    pub tool: Arc<dyn Tool>,
    pub context: ToolContext,
    /// The running calls of the session, so that the user can cancel this one.
    pub calls: ToolCalls,
    pub hooks: Option<Arc<dyn HookRunner>>,
    /// Hears of the hooks that ran.
    pub on_hook: Arc<dyn Fn(HookRun) + Send + Sync>,
}

/// Runs one call through the guarded executor: rights, hooks, checkpoints and limits apply. `None`
/// when the executor gave no result.
pub type RunSurfaceCall =
    Arc<dyn Fn(SurfaceCall) -> BoxFuture<'static, Result<Option<ToolResult>>> + Send + Sync>;

/// Starts the checks of the files of a workspace.
pub type StartDiagnostics = Arc<dyn Fn(&Path) -> Arc<dyn FileDiagnostics> + Send + Sync>;

/// Everything a session is built from beside its options. Cloning is cheap.
#[derive(Clone)]
pub struct SessionParts {
    pub run_agent: RunAgent,
    pub run_surface_call: RunSurfaceCall,
    pub hooks: StartHooks,
    pub language: StartLanguage,
    /// Terminals and background commands of one session.
    pub terminals: Arc<dyn Fn(Option<TerminalSettings>) -> Arc<dyn Terminals> + Send + Sync>,
    /// Checks of written files for a session whose options bring none; the session disposes them.
    pub diagnostics: StartDiagnostics,
    pub reads: Arc<dyn Fn() -> Arc<dyn ReadTracker> + Send + Sync>,
}
