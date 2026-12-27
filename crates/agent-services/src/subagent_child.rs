//! Runs one subagent as a child session with its own tools, permissions and budget. A child asks
//! through the gate of its parent when there is one; without it, requests fail closed.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Error, Result};
use fl_config::HarnessConfig;
use fl_events::command::{Command, RunCommand};
use fl_events::hooks::HookDefinitions;
use fl_events::subagent::{SubagentChildResult, SubagentUsage};
use fl_events::{Event, EventKind, Message, RunStopReason, ToolCall};
use fl_ports::{
    Checkpoints, CommandReply, DictionaryPort, ExecutionBoundary, LoadSessionMedia, MemoryPort,
    ModelProvider, ModuleSessionPort, SaveSessionMedia, SessionHandle, ShellCheckpoints,
    SubagentChildRequest, SubagentChildRunner, ToolRegistry,
};
use fl_proto::difficulty::Difficulty;
use fl_session::{SessionParts, create_session};

use crate::config::usage_price;
use crate::model_options::price_source;
use crate::subagent_report::{ReportInput, format_subagent_report};
use crate::subagent_sandbox::{
    ChildFolder, SubagentIsolation, inherited_folder, isolate_subagent, note_sandbox,
    wants_isolation,
};
use crate::subagent_session::child_options;
use crate::translation::Translation;
use crate::{
    ConfigSource, MakeProvider, MakeReadTool, subagent_model_config, validate_model_choice,
};

/// What the app gives the child sessions of subagents.
pub struct ChildRuntime {
    pub cwd: PathBuf,
    /// As for the prompt: `None` is the folder of the child, `Some(None)` no instructions.
    pub project_root: Option<Option<PathBuf>>,
    pub config: ConfigSource,
    /// The provider of the chat.
    pub provider: Arc<dyn Fn() -> Arc<dyn ModelProvider> + Send + Sync>,
    pub make_provider: MakeProvider,
    pub read_tool: MakeReadTool,
    pub tools: Arc<dyn Fn() -> Arc<dyn ToolRegistry> + Send + Sync>,
    pub trusted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The hooks of the settings; asked only in a trusted project.
    pub hooks: Arc<dyn Fn(&HarnessConfig) -> HookDefinitions + Send + Sync>,
    pub dictionary: Option<Arc<dyn DictionaryPort>>,
    pub modules: Option<Arc<dyn ModuleSessionPort>>,
    pub memory: Option<Arc<dyn MemoryPort>>,
    pub checkpoints: Arc<dyn Checkpoints>,
    pub shell_checkpoints: Arc<dyn Fn() -> Option<Arc<dyn ShellCheckpoints>> + Send + Sync>,
    /// The boundary of the project folder in force now.
    pub boundary: Arc<dyn Fn() -> ExecutionBoundary + Send + Sync>,
    pub save_media: SaveSessionMedia,
    pub load_media: LoadSessionMedia,
    pub parts: SessionParts,
    pub translation: Translation,
}

fn failed(error: &Error) -> SubagentChildResult {
    SubagentChildResult {
        error: Some(error.message.clone()),
        ..SubagentChildResult::default()
    }
}

/// The runner that `task` and review start their subagents with.
pub fn subagent_child_runner(runtime: ChildRuntime) -> SubagentChildRunner {
    let runtime = Arc::new(runtime);
    Arc::new(move |request| {
        let runtime = runtime.clone();
        Box::pin(async move {
            let config = (runtime.config)();
            let mut isolation = None;
            if wants_isolation(&request.spec, &config) {
                let folder = inherited_folder(&request, &runtime.cwd);
                let cwd = folder.map_or_else(|| runtime.cwd.clone(), |folder| folder.cwd);
                let cut = isolate_subagent(cwd, config, (runtime.trusted)(), &request.spec);
                match cut.await {
                    Ok(sandbox) => isolation = Some(sandbox),
                    Err(error) => return Ok(failed(&error)),
                }
            }
            let result = run(&runtime, request, isolation.as_ref()).await;
            // The child is disposed by now: nothing of it runs in the worktree any more.
            let note = match isolation {
                Some(sandbox) => sandbox.finish().await?,
                None => None,
            };
            result.map(|result| note_sandbox(result, note.as_deref()))
        })
    })
}

/// What a child said and called.
#[derive(Default)]
struct Said {
    text: String,
    tool_calls: Vec<ToolCall>,
}

async fn run(
    runtime: &ChildRuntime,
    request: SubagentChildRequest,
    isolation: Option<&SubagentIsolation>,
) -> Result<SubagentChildResult> {
    let config = (runtime.config)();
    let child_config = subagent_model_config(&config, &request.spec, request.parent_model.as_ref());
    let same_model = child_config.provider == config.provider
        && child_config.model == config.model
        && child_config.variant == config.variant;
    let chosen = fl_proto::model_choice::ModelChoice {
        provider: child_config.provider.clone(),
        model: child_config.model.clone(),
        reasoning: child_config.reasoning,
        variant: child_config.variant.clone(),
    };
    let provider = if Arc::ptr_eq(&child_config, &config) {
        Ok((runtime.provider)())
    } else {
        validate_model_choice(&child_config, &chosen).and_then(|()| {
            if same_model {
                Ok((runtime.provider)())
            } else {
                (runtime.make_provider)(&child_config, Some(&child_config.provider))
            }
        })
    };
    let provider = match provider {
        Ok(provider) => provider,
        Err(error) => return Ok(failed(&error)),
    };
    // Its own sandbox first, else the folder of its parent, else the project.
    let folder: Option<ChildFolder> = match isolation {
        Some(sandbox) => Some(sandbox.folder.clone()),
        None => inherited_folder(&request, &runtime.cwd),
    };
    let section = isolation.map(|sandbox| sandbox.section.clone());
    let options = child_options(
        runtime,
        &config,
        &child_config,
        &request,
        provider.clone(),
        folder,
        section,
    )
    .await?;
    let child = create_session(options, &[], runtime.parts.clone())?;

    let said = Arc::new(Mutex::new(Said::default()));
    let subscription = {
        let (said, on_event) = (said.clone(), request.on_event.clone());
        child.subscribe(Arc::new(move |event: &Event| {
            let nested = matches!(
                event.kind,
                EventKind::WorkerEvent { .. }
                    | EventKind::SubagentEvent { .. }
                    | EventKind::SubagentStarted { .. }
                    | EventKind::SubagentFinished { .. }
            );
            if !nested && let Some(on_event) = &on_event {
                on_event(event.kind.clone());
            }
            if let EventKind::MessageFinished(message) = &event.kind {
                let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
                if !fl_base::strings::trim(&message.text).is_empty() {
                    said.text.clone_from(&message.text);
                }
                said.tool_calls.extend(message.tool_calls.iter().cloned());
            }
        }))
    };
    let result = drive(&child_config, &request, child.as_ref(), provider, &said).await;
    drop(subscription);
    child.dispose().await;
    result
}

async fn drive(
    child_config: &Arc<HarnessConfig>,
    request: &SubagentChildRequest,
    child: &dyn SessionHandle,
    provider: Arc<dyn ModelProvider>,
    said: &Mutex<Said>,
) -> Result<SubagentChildResult> {
    let cancelled = || SubagentChildResult {
        error: Some("Subagent was cancelled.".to_owned()),
        ..SubagentChildResult::default()
    };
    if request.signal.is_aborted() {
        return Ok(cancelled());
    }
    let prompt = request
        .messages
        .iter()
        .filter_map(Message::as_user)
        .map(|user| user.content.as_str())
        .filter(|content| !content.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let running = child.send(Command::Run(Box::new(RunCommand {
        prompt,
        difficulty: request.flash.then_some(Difficulty::Flash),
        ..RunCommand::default()
    })));
    tokio::pin!(running);
    let reply = tokio::select! {
        reply = &mut running => reply,
        _ = request.signal.cancelled() => {
            child.send(Command::Stop { mode: None, worker_only: false }).await?;
            running.await
        }
    };
    let CommandReply::Run(result) = reply? else {
        return Err(Error::internal("The subagent run gave no result."));
    };
    let mut usage = SubagentUsage::from(&result.usage);
    usage.cost = result
        .budget
        .as_ref()
        .and_then(|budget| budget.spent.cost_usd);
    let history = child.history();
    let said = std::mem::take(&mut *said.lock().unwrap_or_else(PoisonError::into_inner));
    let mut text = said.text;
    if text.is_empty() {
        let last = history.iter().rev().filter_map(Message::as_assistant);
        text = last
            .map(|message| &message.content)
            .find(|content| !fl_base::strings::trim(content).is_empty())
            .cloned()
            .unwrap_or_default();
    }
    if text.is_empty() {
        text.clone_from(&result.summary);
    }
    let error = match result.stop_reason {
        RunStopReason::Error => Some(if result.summary.is_empty() {
            "Subagent run failed.".to_owned()
        } else {
            result.summary.clone()
        }),
        RunStopReason::Stopped => Some("Subagent was cancelled.".to_owned()),
        RunStopReason::Budget => Some("Subagent stopped before completion: budget.".to_owned()),
        RunStopReason::MaxTurns => {
            Some("Subagent stopped before completion: max_turns.".to_owned())
        }
        _ => None,
    };
    let input = ReportInput {
        request,
        provider,
        provider_id: child_config.provider.clone(),
        model: child_config.model.clone(),
        reasoning: None,
        variant: None,
        history,
        max_tokens: fl_config::max_output_tokens(child_config),
        price: usage_price(child_config),
        price_for: Some(price_source(child_config)),
        cut: request.reports_when_cut
            && matches!(
                result.stop_reason,
                RunStopReason::Budget | RunStopReason::MaxTurns
            ),
    };
    let result = SubagentChildResult {
        text,
        usage,
        turns: Some(result.turns),
        tool_calls: said.tool_calls,
        error,
    };
    Ok(format_subagent_report(input, result).await)
}
