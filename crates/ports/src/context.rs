//! What a running tool may use.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::attachment::AttachmentReference;
use fl_events::{Event, ImagePart, ToolResult};
use fl_proto::image_generation::ImageProgress;
use fl_proto::web_search::WebSearchConfig;

use crate::{
    ApprovalGate, Checkpoints, ContextPages, FileDiagnostics, Mailbox, MemoryRuntime, OsSandbox,
    PermissionEngine, ProviderProtection, QuestionGate, ReadTracker, RunBudget, SandboxPolicy,
    Services, ShellCheckpoints, SubagentHost, SubagentRunnerFactory, Terminals, Tool,
    WatchTerminal,
};

/// Limits of one tool call, from the `tools` settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolLimits {
    pub max_output_bytes: usize,
    pub max_output_lines: usize,
    pub bash_timeout: Duration,
    pub read_limit_lines: usize,
}

/// What a call may touch. Asked again for each call and after an approval.
#[derive(Clone, Default)]
pub struct ExecutionBoundary {
    pub sandbox: Option<Arc<dyn SandboxPolicy>>,
    pub os_sandbox: Option<Arc<OsSandbox>>,
}

/// Reads the boundary in force now.
pub type BoundarySource = Arc<dyn Fn() -> ExecutionBoundary + Send + Sync>;

/// The original words of the person who gave the task; delegated text never supplies authority.
pub type PermissionIntent = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// Describes a picture in words: `(image, focus, signal)`. Set when a vision model is configured.
pub type InspectImage = Arc<
    dyn Fn(ImagePart, Option<String>, Abort) -> BoxFuture<'static, Result<String>> + Send + Sync,
>;

/// Keeps pictures with the session and gives their references.
pub type SaveMedia = Arc<
    dyn Fn(Vec<ImagePart>) -> BoxFuture<'static, Result<Vec<AttachmentReference>>> + Send + Sync,
>;

/// Reads the journal of the session with the events of its subagents.
pub type ReadJournal = Arc<dyn Fn() -> BoxFuture<'static, Result<Vec<Event>>> + Send + Sync>;

/// Given the contents of the items an update carries, those of open items of this run it left out.
pub type OmittedTodos = Arc<dyn Fn(&[String]) -> Vec<String> + Send + Sync>;

/// Tools as a tool calls them: with the same validation, permissions, hooks and logs.
pub trait NestedTools: Send + Sync {
    /// An active tool of the session: built-in, MCP or module.
    fn resolve(&self, name: &str) -> Option<Arc<dyn Tool>>;

    /// Names of the active tools.
    fn names(&self) -> Vec<String>;

    /// Runs a tool as a call inside the current one; `context` is that of the outer call.
    fn invoke(
        &self,
        tool: Arc<dyn Tool>,
        args: serde_json::Value,
        context: ToolContext,
    ) -> BoxFuture<'static, ToolResult>;
}

/// Where a running call shows how it goes. Each report also extends its timeout.
pub trait ToolProgress: Send + Sync {
    /// Text for the card of the call.
    fn output(&self, text: &str);

    /// How a generated picture comes along. Only for the interface, never for the model.
    fn image(&self, image: ImageProgress);

    /// Something goes on that has nothing to show.
    fn alive(&self);
}

/// Everything a running tool may use. Cloning is cheap; a caller changes its own copy.
///
/// An absent port means that the session has no such ability, and the tool says so to the model.
#[derive(Clone)]
pub struct ToolContext {
    pub native_video: bool,
    pub modalities: Option<Arc<Vec<String>>>,
    pub session_id: Arc<str>,
    /// Id of the running call.
    pub call_id: Option<Arc<str>>,
    /// Folder the session works in.
    pub cwd: Arc<Path>,
    pub signal: Abort,
    /// Folder for full outputs of tools.
    pub log_dir: Arc<Path>,
    pub limits: ToolLimits,
    pub reads: Arc<dyn ReadTracker>,

    /// Set by the guarded executor of module surfaces, never read from arguments.
    pub from_module_surface: bool,
    /// Protection of the provider that produced this call.
    pub provider_protection: Option<Arc<dyn ProviderProtection>>,
    pub task_budget: Option<Arc<dyn RunBudget>>,
    pub services: Option<Arc<dyn Services>>,
    pub tools: Option<Arc<dyn NestedTools>>,
    pub progress: Option<Arc<dyn ToolProgress>>,
    /// Ends a wait early without ending the call, as when a message of the user arrives.
    pub wait_signal: Option<Abort>,

    pub inspect_image: Option<InspectImage>,
    pub save_media: Option<SaveMedia>,
    pub omitted_todos: Option<OmittedTodos>,
    pub memory: Option<Arc<dyn MemoryRuntime>>,
    /// Set where the user can be asked.
    pub questions: Option<Arc<dyn QuestionGate>>,
    pub context_pages: Option<Arc<dyn ContextPages>>,

    pub subagents: Option<Arc<dyn SubagentHost>>,
    pub subagent_runner: Option<SubagentRunnerFactory>,
    pub subagent_journal: Option<ReadJournal>,
    /// The mailbox of a subagent, inside its own session.
    pub child_inbox: Option<Arc<dyn Mailbox>>,

    pub diagnostics: Option<Arc<dyn FileDiagnostics>>,
    pub checkpoints: Option<Arc<dyn Checkpoints>>,
    /// Snapshots around bash, terminal and background jobs, so shell changes can be undone too.
    pub shell_checkpoints: Option<Arc<dyn ShellCheckpoints>>,
    pub terminals: Option<Arc<dyn Terminals>>,
    pub watch_terminal: Option<WatchTerminal>,

    pub permissions: Option<Arc<dyn PermissionEngine>>,
    /// Waits for the answer of the user when a permission asks.
    pub approvals: Option<Arc<dyn ApprovalGate>>,
    /// Session whose approvals a subagent asks through; `session_id` when absent.
    pub approval_session_id: Option<Arc<str>>,
    /// Who asks, shown in the approval.
    pub permission_actor: Option<Arc<str>>,
    pub permission_intent: Option<PermissionIntent>,
    /// The boundary of this call. `security` has the one in force now.
    pub boundary: ExecutionBoundary,
    pub security: Option<BoundarySource>,
    /// Outside roots authorized for this prepared call; never supplied by arguments.
    pub authorized_external_paths: Arc<Vec<PathBuf>>,

    /// Extra variables for commands of the session.
    pub env: Arc<BTreeMap<String, String>>,
    pub scratch_dir: Option<Arc<Path>>,
    /// Values to remove from logs.
    pub secrets: Arc<Vec<String>>,
    /// The model edits by line hashes.
    pub hashline: bool,
    pub web_search: Option<Arc<WebSearchConfig>>,
}

impl ToolContext {
    /// A context with what every call has and no other ability.
    pub fn new(
        session_id: &str,
        cwd: &Path,
        log_dir: &Path,
        limits: ToolLimits,
        reads: Arc<dyn ReadTracker>,
        signal: Abort,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            native_video: false,
            modalities: None,
            call_id: None,
            cwd: cwd.into(),
            signal,
            log_dir: log_dir.into(),
            limits,
            reads,
            from_module_surface: false,
            provider_protection: None,
            task_budget: None,
            services: None,
            tools: None,
            progress: None,
            wait_signal: None,
            inspect_image: None,
            save_media: None,
            omitted_todos: None,
            memory: None,
            questions: None,
            context_pages: None,
            subagents: None,
            subagent_runner: None,
            subagent_journal: None,
            child_inbox: None,
            diagnostics: None,
            checkpoints: None,
            shell_checkpoints: None,
            terminals: None,
            watch_terminal: None,
            permissions: None,
            approvals: None,
            approval_session_id: None,
            permission_actor: None,
            permission_intent: None,
            boundary: ExecutionBoundary::default(),
            security: None,
            authorized_external_paths: Arc::default(),
            env: Arc::default(),
            scratch_dir: None,
            secrets: Arc::default(),
            hashline: false,
            web_search: None,
        }
    }

    /// The boundary in force now, or that of the call where nothing refreshes it.
    pub fn current_boundary(&self) -> ExecutionBoundary {
        self.security
            .as_ref()
            .map_or_else(|| self.boundary.clone(), |read| read())
    }

    /// The session that owns the chat: the parent for a subagent.
    pub fn owner_session(&self) -> &str {
        self.approval_session_id
            .as_deref()
            .unwrap_or(&self.session_id)
    }

    /// Shows text on the card of the call.
    pub fn report_output(&self, text: &str) {
        if let Some(progress) = &self.progress {
            progress.output(text);
        }
    }
}
