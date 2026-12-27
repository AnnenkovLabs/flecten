//! What a run of the loop and a compaction work with.

use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result};
use fl_context::CompactionState;
use fl_context::dictionary::DictionaryRuntime;
use fl_events::attachment::AttachmentReference;
use fl_events::context_summary::SummaryFields;
use fl_events::event::RunRole;
use fl_events::{ImagePart, Usage};
use fl_memory::{MemoryRuntime, PageWriter};
use fl_ports::{
    ContextLimits, EventSink, HookRunner, ModelProvider, ModuleSessionPort, ProbeInput,
    PromptTextPart, ResponseFormat, RunClock, RunLanguage, SkillSessionPort, SteeringMessage,
    StuckKind, ToolCalls, ToolContext, ToolRegistry,
};
use fl_proto::compaction::{CompactionReason, CompactionTrigger};
use fl_proto::difficulty::Difficulty;
use fl_proto::reasoning_effort::ReasoningEffort;

use crate::history::ChatHistory;

/// Why the loop asks for a compaction. Without one the user asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionCause {
    /// The model ended a logical page.
    PageCheckpoint,
    /// The provider refused the request as too long: the older half is summarized.
    OverflowHalf,
    /// It was refused again: only the newest messages stay.
    OverflowDeep,
}

/// A compaction somebody asked for, with what was already said about it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CompactionRequest {
    /// Set when a row for it is on screen already: scheduled, or started by the caller.
    pub id: Option<String>,
    pub trigger: Option<CompactionTrigger>,
    pub focus: Option<String>,
    /// The caller announced the start itself.
    pub started: bool,
    /// The caller asked the model and it gave nothing.
    pub fallback: bool,
    pub cause: Option<CompactionCause>,
    /// The summary the model wrote in its own context.
    pub precomputed_summary: Option<SummaryFields>,
}

/// What came of a compaction or of the check whether one is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactionResult {
    pub compacted: bool,
    /// Estimated size of the next request.
    pub used: u64,
    /// Why nothing changed.
    pub reason: Option<CompactionReason>,
}

/// Takes the compaction that waits, once.
pub type TakeCompactionRequest = Arc<dyn Fn() -> Option<CompactionRequest> + Send + Sync>;

/// The file of the plan the user approved, by chat id.
pub type ApprovedPlan = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What compaction needs. The loop has it for every request, the session for an idle chat.
#[derive(Clone)]
pub struct CompactionOptions {
    pub role: Option<RunRole>,
    pub provider: Arc<dyn ModelProvider>,
    pub tools: Arc<dyn ToolRegistry>,
    pub system: Arc<str>,
    /// The blocks of `system`; empty when it was not built from blocks.
    pub system_parts: Arc<Vec<PromptTextPart>>,
    pub limits: ContextLimits,
    /// Output limit of one answer.
    pub max_tokens: u64,
    pub reasoning: Option<ReasoningEffort>,
    pub variant: Option<String>,
    /// Stops automatic compaction of the chat after failures in a row.
    pub breaker: Arc<Mutex<CompactionState>>,
    /// Pages the model writes at a compaction; mechanical pages without it.
    pub page_writer: Option<Arc<PageWriter>>,
    pub take_request: Option<TakeCompactionRequest>,
    pub signal: Abort,
    /// Ends the run after the work in progress, before another request.
    pub stop_signal: Option<Abort>,
    pub emit: EventSink,
    pub hooks: Option<Arc<dyn HookRunner>>,
    pub language: Option<Arc<dyn RunLanguage>>,
    pub approved_plan: Option<ApprovedPlan>,
    /// The context of every tool call, before a call sets its own id and signal.
    pub tool_context: ToolContext,
}

impl CompactionOptions {
    /// Options with what every run has. The run stops with the signal of `tool_context`.
    pub fn new(
        provider: Arc<dyn ModelProvider>,
        tools: Arc<dyn ToolRegistry>,
        system: &str,
        limits: ContextLimits,
        max_tokens: u64,
        emit: EventSink,
        tool_context: ToolContext,
    ) -> Self {
        Self {
            role: None,
            provider,
            tools,
            system: system.into(),
            system_parts: Arc::default(),
            limits,
            max_tokens,
            reasoning: None,
            variant: None,
            breaker: Arc::default(),
            page_writer: None,
            take_request: None,
            signal: tool_context.signal.clone(),
            stop_signal: None,
            emit,
            hooks: None,
            language: None,
            approved_plan: None,
            tool_context,
        }
    }

    /// Stops with the run and with a graceful end, which leaves no time for a summary.
    pub(crate) fn summary_signal(&self) -> Abort {
        match &self.stop_signal {
            Some(stop) => Abort::any(&[self.signal.clone(), stop.clone()]),
            None => self.signal.clone(),
        }
    }
}

/// Told about circles a run goes in; `None` when it found its way out.
pub type OnStuck = Arc<dyn Fn(Option<StuckKind>) + Send + Sync>;

/// The guards around a run.
#[derive(Clone, Default)]
pub struct RunGuardOptions {
    /// Thinks more at the start and the end than in the middle, for models trained with levels.
    pub reasoning_sandwich: bool,
    /// Short notices to reflect after a row of failures or of reading.
    pub step_reflection: bool,
    pub on_stuck: Option<OnStuck>,
}

/// Where a finished pass over the same history goes on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResumedRun {
    pub turns: u32,
    pub usage: Usage,
}

/// Loads attachments of the session with their bytes.
pub type LoadMedia = Arc<
    dyn Fn(Vec<AttachmentReference>) -> BoxFuture<'static, Result<Vec<ImagePart>>> + Send + Sync,
>;
/// Takes the messages that came while the run was busy.
pub type TakeSteering =
    Arc<dyn Fn() -> BoxFuture<'static, Result<Vec<SteeringMessage>>> + Send + Sync>;
/// Ends when the started tool calls are written to the journal.
pub type PersistToolStart = Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>;
/// Gives a text when there is something to say.
pub type RunText = Arc<dyn Fn() -> Option<String> + Send + Sync>;
/// Asks a question that is answered with yes or no.
pub type RunCheck = Arc<dyn Fn() -> BoxFuture<'static, Result<bool>> + Send + Sync>;
/// Estimates the progress beside the run.
pub type ProgressProbe = Arc<dyn Fn(ProbeInput) + Send + Sync>;

/// What a run of the loop works with.
#[derive(Clone)]
pub struct LoopOptions {
    pub base: CompactionOptions,
    /// The conversation the run goes on with.
    pub history: ChatHistory,

    /// Words of the person; absent for prompts of the harness and of another agent.
    pub user_source: Option<String>,
    pub allow_user_memory: bool,
    /// The prompt is a continuation by the harness, not prose of a person.
    pub synthetic_prompt: bool,
    /// When the prompt reached the model; its text says so already.
    pub sent_at: Option<i64>,
    /// Mode the prompt carries or goes on with; stored with the message.
    pub difficulty: Option<Difficulty>,
    pub recordings: Option<Vec<fl_events::message::Recording>>,
    pub attachments: Vec<ImagePart>,
    /// The task in the words it was given, for the critic of the changes.
    pub original_prompt: Option<String>,
    /// Text about the project that stands after the first message.
    pub preflight_text: Option<String>,
    pub response_format: Option<ResponseFormat>,

    pub memory: Option<MemoryRuntime>,
    pub dictionary: Option<Arc<tokio::sync::Mutex<DictionaryRuntime>>>,
    pub modules: Option<Arc<dyn ModuleSessionPort>>,
    pub skills: Option<Arc<dyn SkillSessionPort>>,
    pub load_media: Option<LoadMedia>,

    /// Zero runs until the end, a stop or a budget.
    pub max_turns: u32,
    pub continuations: u32,
    pub parallel_tools: bool,
    /// Why the work is not done although the model says so.
    pub completion_guard: Option<RunText>,
    pub take_steering: Option<TakeSteering>,
    /// The running calls, so the user can cancel one of them.
    pub calls: Option<ToolCalls>,
    /// A tool may not act before its start can be recovered from the journal.
    pub persist_tool_start: Option<PersistToolStart>,
    /// Text of the limit that is used up; no request goes out after that.
    pub budget_exhausted: Option<RunText>,
    pub clock: Option<Arc<dyn RunClock>>,
    pub guards: RunGuardOptions,
    /// Adds a line about context, cache, time and step to the results of tools.
    pub turn_meter: bool,
    pub progress_probe: Option<ProgressProbe>,

    /// Fast check of the project that runs after changes.
    pub shadow_check_command: Option<String>,
    /// Checks the work before it counts as done: first the command, then a critic of the changes.
    pub critic: bool,
    /// Whether a second agent looks at this run in Persistent; not while Twin reviews it.
    pub fresh_look: Option<RunCheck>,
    /// Set when this is another pass over the same history.
    pub resume: Option<ResumedRun>,
}

impl LoopOptions {
    /// Options for a run without limits of turns and without any extra ability.
    pub fn new(base: CompactionOptions, history: ChatHistory) -> Self {
        Self {
            base,
            history,
            user_source: None,
            allow_user_memory: false,
            synthetic_prompt: false,
            sent_at: None,
            difficulty: None,
            recordings: None,
            attachments: Vec::new(),
            original_prompt: None,
            preflight_text: None,
            response_format: None,
            memory: None,
            dictionary: None,
            modules: None,
            skills: None,
            load_media: None,
            max_turns: 0,
            continuations: 0,
            parallel_tools: false,
            completion_guard: None,
            take_steering: None,
            calls: None,
            persist_tool_start: None,
            budget_exhausted: None,
            clock: None,
            guards: RunGuardOptions::default(),
            turn_meter: false,
            progress_probe: None,
            shadow_check_command: None,
            critic: false,
            fresh_look: None,
            resume: None,
        }
    }
}
