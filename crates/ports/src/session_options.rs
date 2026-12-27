//! What a caller hands to a session.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::attachment::AttachmentReference;
use fl_events::context_reference::ContextReference;
use fl_events::event::RunRole;
use fl_events::hooks::HookDefinitions;
use fl_events::prompt_stamp::PromptStamp;
use fl_events::provider::ModelRequest;
use fl_events::queue::SerializedQueue;
use fl_events::vision::VisionUsage;
use fl_events::{Event, ImagePart, Message, Usage, UsagePrice};
use fl_proto::mcp::McpProblemKind;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::session_state::SessionPhase;
use fl_proto::web_search::WebSearchConfig;

use crate::{
    ApprovalGate, BoundarySource, BudgetLimits, Checkpoints, DictionaryPort, EventSink,
    ExecutionBoundary, FileDiagnostics, LanguageOptions, Mailbox, MemoryPort, ModelProvider,
    ModuleSessionPort, PageSink, PermissionEngine, PermissionIntent, PromptTextPart, ReadTracker,
    ResponseFormat, RunBudget, RunClock, Services, ShellCheckpoints, SkillSessionPort,
    SteeringMessage, StuckKind, SubagentRunnerFactory, TerminalLifecycle, TerminalSettings,
    ToolLimits, ToolRegistry, WatchTerminal,
};

/// How much of the window of a model a session uses, in tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextLimits {
    pub window: u64,
    /// Kept free for the answer.
    pub reserve: u64,
    /// Compacts earlier than the window needs.
    pub working_set_tokens: Option<u64>,
}

/// How the loop runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopLimits {
    pub max_turns: u32,
    /// How often a reply that ended without `done` is asked to go on.
    pub continuations: u32,
    pub parallel_tools: bool,
    pub step_reflection: bool,
    /// Thinks more at the start and the end of a run than in the middle.
    pub reasoning_sandwich: bool,
}

/// Limits of the check whether a goal is met.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GoalBudget {
    pub max_attempts: Option<u32>,
    pub max_duration_ms: Option<u64>,
}

/// The state of a run for one short question about its progress.
#[derive(Clone)]
pub struct ProbeInput {
    /// The request that was just served.
    pub request: ModelRequest,
    pub provider: Arc<dyn ModelProvider>,
    pub services: Option<Arc<dyn Services>>,
    pub signal: Abort,
    pub stop_signal: Option<Abort>,
    /// Receipt of the request that was just served.
    pub usage: Usage,
    pub emit: EventSink,
}

/// Describes pictures for a model that cannot see them.
pub trait VisionDescriber: Send + Sync {
    fn describe(
        &self,
        image: ImagePart,
        focus: Option<String>,
        signal: Abort,
        on_usage: Arc<dyn Fn(VisionUsage) + Send + Sync>,
    ) -> BoxFuture<'static, Result<String>>;
}

/// The clock of the run in progress.
pub type ClockSource = Arc<dyn Fn() -> Option<Arc<dyn RunClock>> + Send + Sync>;
/// Takes the notices that wait, at a safe point between two steps.
pub type TakeNotices = Arc<dyn Fn() -> BoxFuture<'static, Vec<SteeringMessage>> + Send + Sync>;
/// Takes what the user did in a generated summary, by session id.
pub type TakeSummaryContext = Arc<dyn Fn(&str) -> Option<ContextReference> + Send + Sync>;
/// Takes what widgets of MCP servers reported, by session id.
pub type TakeAppContexts = Arc<dyn Fn(&str) -> Vec<ContextReference> + Send + Sync>;
/// MCP servers that are off because of a problem.
pub type ConnectorTrouble = Arc<dyn Fn() -> BTreeMap<String, McpProblemKind> + Send + Sync>;
/// A text of the runtime, `None` when there is nothing to say.
pub type RuntimeText = Arc<dyn Fn() -> Option<String> + Send + Sync>;
/// Price of a model by provider id and model.
pub type PriceSource = Arc<dyn Fn(&str, &str) -> Option<UsagePrice> + Send + Sync>;
/// Reads the journal of a session with the events of its subagents.
pub type ReadSessionJournal =
    Arc<dyn Fn(String) -> BoxFuture<'static, Result<Vec<Event>>> + Send + Sync>;
/// The pages of a session: its id, and the session whose history it shows when that is another one.
pub type PageSinkSource = Arc<dyn Fn(&str, Option<&str>) -> Arc<dyn PageSink> + Send + Sync>;
/// Replaces a slash command by its prompt.
pub type ExpandPrompt = Arc<dyn Fn(String) -> BoxFuture<'static, Result<String>> + Send + Sync>;
/// Loads the conversation of a session.
pub type LoadHistory =
    Arc<dyn Fn(String) -> BoxFuture<'static, Result<Vec<Message>>> + Send + Sync>;
/// Keeps attachments with a session.
pub type SaveSessionMedia = Arc<
    dyn Fn(String, Vec<ImagePart>, usize) -> BoxFuture<'static, Result<Vec<AttachmentReference>>>
        + Send
        + Sync,
>;
/// Reads attachments of a session; one that is gone is an error.
pub type LoadSessionMedia = Arc<
    dyn Fn(String, Vec<AttachmentReference>) -> BoxFuture<'static, Result<Vec<ImagePart>>>
        + Send
        + Sync,
>;
/// Writes the queue of a session to disk.
pub type SaveQueue =
    Arc<dyn Fn(String, SerializedQueue) -> BoxFuture<'static, Result<()>> + Send + Sync>;
/// Writes an event to the journal; a run ends only after its events are written.
pub type PersistEvent = Arc<dyn Fn(Event) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Everything a session works with. Cloning is cheap. An absent port switches its ability off.
#[derive(Clone)]
pub struct SessionOptions {
    pub cwd: PathBuf,
    pub provider: Arc<dyn ModelProvider>,
    pub provider_id: String,
    pub model: String,
    pub tools: Arc<dyn ToolRegistry>,
    pub system: Arc<str>,
    pub limits: ToolLimits,
    pub max_output_tokens: u64,
    pub context: ContextLimits,
    pub run_loop: LoopLimits,
    /// Folder for the tool outputs of a session.
    pub log_dir: Arc<dyn Fn(&str) -> PathBuf + Send + Sync>,

    /// The half of a Talker and Worker chat; `None` for a single agent.
    pub role: Option<RunRole>,
    /// The pieces `system` is made of, for translation and caching.
    pub system_parts: Option<Arc<Vec<PromptTextPart>>>,
    /// Stored with every run.
    pub prompt_stamp: Option<Arc<PromptStamp>>,
    pub response_format: Option<ResponseFormat>,
    pub reasoning: Option<ReasoningEffort>,
    /// Levels the model has.
    pub reasoning_levels: Option<Arc<Vec<ReasoningEffort>>>,
    pub variant: Option<String>,
    /// The types of sound the protocol takes; `None` takes them all.
    pub audio_types: Option<Vec<String>>,
    /// What the model can read, such as `text` and `image`; `None` when that is unknown.
    pub modalities: Option<Arc<Vec<String>>>,
    /// Looks at the workspace before the first turn of a new chat.
    pub preflight: bool,
    /// Runs the checks of the project in the background after edits.
    pub shadow_verify: bool,
    /// Lets a second model look at the changes.
    pub critic: bool,
    /// Adds a line about time and tokens to notices of tools.
    pub turn_meter: bool,

    pub clock: Option<ClockSource>,
    pub goal: Option<GoalBudget>,
    /// Limits of every run.
    pub budgets: BudgetLimits,
    /// Shared by all roles and side requests of a task.
    pub task_budget: Option<Arc<dyn RunBudget>>,
    /// Without a price the cost limit cannot apply.
    pub price: Option<UsagePrice>,
    pub price_for: Option<PriceSource>,
    /// Why the budget shared with another part of the chat is used up.
    pub external_budget_exhausted: Option<RuntimeText>,

    pub modules: Option<Arc<dyn ModuleSessionPort>>,
    pub skills: Option<Arc<dyn SkillSessionPort>>,
    pub hooks: HookDefinitions,
    pub memory: Option<Arc<dyn MemoryPort>>,
    pub dictionary: Option<Arc<dyn DictionaryPort>>,
    pub language: Option<LanguageOptions>,
    pub vision: Option<Arc<dyn VisionDescriber>>,
    pub web_search: Option<Arc<WebSearchConfig>>,

    pub progress_probe: Option<Arc<dyn Fn(ProbeInput) + Send + Sync>>,
    /// Told when a Worker goes in circles, and with `None` when it works again.
    pub on_worker_stuck: Option<Arc<dyn Fn(Option<StuckKind>) + Send + Sync>>,
    pub watch_terminal: Option<WatchTerminal>,
    pub take_notices: Option<TakeNotices>,
    pub take_summary_context: Option<TakeSummaryContext>,
    pub take_app_contexts: Option<TakeAppContexts>,
    pub connector_trouble: Option<ConnectorTrouble>,
    /// Why the run may not finish yet, as while independent work is open.
    pub completion_guard: Option<RuntimeText>,
    /// True while somebody outside the session, such as Twin, reviews its result.
    pub reviewed_outside: Option<Arc<dyn Fn() -> BoxFuture<'static, bool> + Send + Sync>>,

    pub permissions: Option<Arc<dyn PermissionEngine>>,
    /// How long a call waits for the user; five minutes when `None`, zero refuses at once.
    pub approval_timeout: Option<Duration>,
    /// Asks through another session, as a subagent does.
    pub inherited_approvals: Option<Arc<dyn ApprovalGate>>,
    pub approval_session_id: Option<String>,
    /// Who asks, shown in the approval.
    pub permission_actor: Option<String>,
    pub permission_intent: Option<PermissionIntent>,
    /// The boundary at the start; `security` has the one in force now.
    pub boundary: ExecutionBoundary,
    pub security: Option<BoundarySource>,

    pub reads: Option<Arc<dyn ReadTracker>>,
    pub diagnostics: Option<Arc<dyn FileDiagnostics>>,
    pub checkpoints: Option<Arc<dyn Checkpoints>>,
    pub shell_checkpoints: Option<Arc<dyn ShellCheckpoints>>,
    /// Extra variables for commands, such as the port of a sandbox.
    pub env: Arc<BTreeMap<String, String>>,
    pub terminal: Option<TerminalSettings>,
    pub on_terminal_lifecycle: Option<Arc<dyn Fn(TerminalLifecycle) + Send + Sync>>,

    pub subagent_runner: Option<SubagentRunnerFactory>,
    /// The mailbox of a subagent, for its own session.
    pub child_inbox: Option<Arc<dyn Mailbox>>,

    /// Session this handle starts with; a new chat gets its id with the first run.
    pub session_id: Option<String>,
    pub initial_phase: Option<SessionPhase>,
    /// The last run of the session did not end.
    pub interrupted: bool,
    /// Queue restored from disk.
    pub queue: Option<SerializedQueue>,
    pub save_queue: Option<SaveQueue>,
    pub read_journal: Option<ReadSessionJournal>,
    pub load_history: Option<LoadHistory>,
    pub pages: Option<PageSinkSource>,
    pub expand_prompt: Option<ExpandPrompt>,
    pub save_media: Option<SaveSessionMedia>,
    pub load_media: Option<LoadSessionMedia>,
    pub on_event: Option<PersistEvent>,
    /// Current keys, only for cleaning logs.
    pub secrets: Option<Arc<dyn Fn() -> Vec<String> + Send + Sync>>,
}

impl SessionOptions {
    /// A session with a model and tools and no other ability. Its logs go to `<cwd>/logs`.
    pub fn bare(
        cwd: &Path,
        provider: Arc<dyn ModelProvider>,
        tools: Arc<dyn ToolRegistry>,
        system: Arc<str>,
        limits: ToolLimits,
    ) -> Self {
        let logs = cwd.join("logs");
        SessionOptions {
            provider_id: provider.id().to_owned(),
            model: provider.model().to_owned(),
            cwd: cwd.to_owned(),
            provider,
            tools,
            system,
            limits,
            max_output_tokens: 8192,
            context: ContextLimits {
                window: 200_000,
                reserve: 8192,
                working_set_tokens: None,
            },
            run_loop: LoopLimits {
                max_turns: 20,
                continuations: 2,
                parallel_tools: true,
                step_reflection: false,
                reasoning_sandwich: false,
            },
            log_dir: Arc::new(move |_| logs.clone()),
            role: None,
            system_parts: None,
            prompt_stamp: None,
            response_format: None,
            reasoning: None,
            reasoning_levels: None,
            variant: None,
            modalities: None,
            audio_types: None,
            preflight: false,
            shadow_verify: false,
            critic: false,
            turn_meter: false,
            clock: None,
            goal: None,
            budgets: BudgetLimits::default(),
            task_budget: None,
            price: None,
            price_for: None,
            external_budget_exhausted: None,
            modules: None,
            skills: None,
            hooks: Default::default(),
            memory: None,
            dictionary: None,
            language: None,
            vision: None,
            web_search: None,
            progress_probe: None,
            on_worker_stuck: None,
            watch_terminal: None,
            take_notices: None,
            take_summary_context: None,
            take_app_contexts: None,
            connector_trouble: None,
            completion_guard: None,
            reviewed_outside: None,
            permissions: None,
            approval_timeout: None,
            inherited_approvals: None,
            approval_session_id: None,
            permission_actor: None,
            permission_intent: None,
            boundary: ExecutionBoundary::default(),
            security: None,
            reads: None,
            diagnostics: None,
            checkpoints: None,
            shell_checkpoints: None,
            env: Arc::default(),
            terminal: None,
            on_terminal_lifecycle: None,
            subagent_runner: None,
            child_inbox: None,
            session_id: None,
            initial_phase: None,
            interrupted: false,
            queue: None,
            save_queue: None,
            read_journal: None,
            load_history: None,
            pages: None,
            expand_prompt: None,
            save_media: None,
            load_media: None,
            on_event: None,
            secrets: None,
        }
    }
}
