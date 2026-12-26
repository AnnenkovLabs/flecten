//! A compaction while no run is active.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use fl_agent_context::{
    ChatHistory, CompactionOptions, CompactionRequest, CompactionResult, compact_context_if_needed,
};
use fl_base::{Abort, BoxFuture, Result};
use fl_events::event::UsagePurpose;
use fl_events::{EventKind, Message, UserMessage};
use fl_ports::{
    EventSink, LanguageStart, MemoryRuntime as _, SessionLanguage, SessionOptions,
    TranslatedSystem, TranslationUsage,
};
use fl_proto::compaction::{CompactionProgress, CompactionReason, CompactionStatus};
use futures_util::FutureExt;

use crate::available_tools::session_tools;
use crate::compaction::{IdleEnd, IdleOutcome, compaction_id, estimate, manual};
use crate::hooks::SessionHooks;
use crate::memory::session_memory;
use crate::runtime::{Runtime, lock};
use crate::side_models::prepare_history;
use crate::tool_options::{SharedTools, session_tool_context};

/// What follows a compaction, in the step that ends it.
pub(crate) type After = Box<dyn FnOnce(&Arc<Runtime>) + Send>;

/// A compaction outside a run.
pub(crate) struct Idle {
    pub session_id: String,
    pub history: ChatHistory,
    pub request: CompactionRequest,
    pub tell: EventSink,
}

/// Compacts while no run is active and announces both ends. What goes wrong is told as an event.
pub(crate) fn compact_idle(runtime: &Arc<Runtime>, idle: Idle, after: After) -> IdleEnd {
    let Idle {
        session_id,
        history,
        request,
        tell,
    } = idle;
    let id = request.id.clone().unwrap_or_else(compaction_id);
    let controller = Abort::new();
    let (done, end) = tokio::sync::oneshot::channel::<IdleOutcome>();
    let end: BoxFuture<'static, IdleOutcome> =
        Box::pin(async move { end.await.unwrap_or_default() });
    let end = end.shared();
    // Set before anybody hears of the start, so the session reads as busy already.
    runtime
        .compaction
        .begin_idle(controller.clone(), end.clone());
    tell(EventKind::ContextCompaction(CompactionProgress {
        before: Some(estimate(&runtime.options(), &history)),
        focus: request.focus.clone(),
        ..manual(&id, CompactionStatus::Started)
    }));
    let request = CompactionRequest {
        id: Some(id.clone()),
        started: true,
        ..request
    };
    let runtime = runtime.clone();
    fl_base::task::spawn(
        "compaction",
        Box::pin(async move {
            let ended = Arc::new(AtomicBool::new(false));
            let report: EventSink = {
                let (ended, tell) = (ended.clone(), tell.clone());
                Arc::new(move |event| {
                    let end = match &event {
                        EventKind::ContextCompacted(_) => Some(true),
                        EventKind::ContextCompaction(progress) => {
                            Some(progress.status != CompactionStatus::Started)
                        }
                        _ => None,
                    };
                    if let Some(end) = end {
                        ended.store(end, Ordering::Relaxed);
                    }
                    tell(event);
                })
            };
            let work = compact(
                runtime.clone(),
                session_id,
                history,
                request,
                controller.clone(),
                report,
            );
            let result = fl_base::task::detached("compaction work", Box::pin(work)).await;
            let aborted = controller.is_aborted();
            let (reason, detail, outcome) = match result {
                Ok(result) if aborted => (CompactionReason::Aborted, None, result.into()),
                Ok(result) => (CompactionReason::NothingToCompact, None, result.into()),
                Err(error) => {
                    let reason = if aborted {
                        CompactionReason::Aborted
                    } else {
                        CompactionReason::Error
                    };
                    let outcome = IdleOutcome {
                        compacted: false,
                        reason: Some(reason),
                    };
                    (reason, (!aborted).then_some(error.message), outcome)
                }
            };
            if !ended.load(Ordering::Relaxed) {
                let status = if aborted {
                    CompactionStatus::Cancelled
                } else {
                    CompactionStatus::Failed
                };
                tell(EventKind::ContextCompaction(CompactionProgress {
                    reason: Some(reason),
                    detail,
                    ..manual(&id, status)
                }));
            }
            runtime.post(move |runtime| {
                runtime.compaction.end_idle();
                runtime.publish();
                after(runtime);
                let _ = done.send(outcome);
            });
        }),
    );
    end
}

impl From<CompactionResult> for IdleOutcome {
    fn from(result: CompactionResult) -> Self {
        Self {
            compacted: result.compacted,
            reason: result.reason,
        }
    }
}

/// The language of a compaction outside a run.
fn idle_language(
    runtime: &Runtime,
    options: &SessionOptions,
    signal: &Abort,
    report: &EventSink,
) -> Option<Arc<dyn SessionLanguage>> {
    let selected = options.language.clone()?;
    let (provider, model) = (
        selected.provider_id.clone(),
        selected.client.model().to_owned(),
    );
    let on_usage = {
        let report = report.clone();
        Arc::new(move |receipt: TranslationUsage| {
            let purpose = Some(UsagePurpose::Translation);
            let (provider, model) = (Some(provider.clone()), Some(model.clone()));
            report(if receipt.reported {
                EventKind::Usage {
                    usage: receipt.usage,
                    purpose,
                    provider,
                    model,
                    duration_ms: Some(receipt.duration_ms as f64),
                }
            } else {
                EventKind::UsageUnavailable {
                    purpose,
                    provider,
                    model,
                }
            });
        })
    };
    let failed = report.clone();
    Some((runtime.parts.language)(LanguageStart {
        options: selected,
        signal: signal.clone(),
        on_usage,
        on_failure: Arc::new(move || {
            failed(EventKind::TranslationFailed {
                message: "Could not translate summary. Showing English original.".to_owned(),
            });
        }),
    }))
}

async fn compact(
    runtime: Arc<Runtime>,
    session_id: String,
    history: ChatHistory,
    request: CompactionRequest,
    signal: Abort,
    report: EventSink,
) -> Result<CompactionResult> {
    signal.check()?;
    let options = runtime.options();
    if let Some(modules) = &options.modules {
        let messages = history.messages();
        modules
            .prepare(&session_id, &messages, signal.clone())
            .await?;
    }
    let language = idle_language(&runtime, &options, &signal, &report);
    let (system, parts) = match &language {
        Some(language) => {
            let translated = translated_history(&**language, &options, &history).await?;
            (translated.text.into(), Arc::new(translated.parts))
        }
        None => (
            options.system.clone(),
            options.system_parts.clone().unwrap_or_default(),
        ),
    };
    let memory = session_memory(&options, &session_id, &system, &history);
    let tools = session_tools(&options, &*runtime.diagnostics, memory.is_some(), false);
    let tools = runtime
        .stable_tools
        .keep(tools, &session_id, &history, &options.model)
        .for_session(&history.messages());
    let writer = runtime
        .compaction
        .writer(&session_id, &options, memory.clone(), report.clone())
        .await?;
    let shared = SharedTools {
        reads: runtime.reads.of(&session_id, &options),
        approvals: &runtime.approvals,
        questions: &runtime.questions,
    };
    let context = session_tool_context(&options, &session_id, signal.clone(), shared);
    let emit: EventSink = {
        let (runtime, session_id) = (runtime.clone(), session_id.clone());
        let report = report.clone();
        Arc::new(move |event| {
            runtime.compaction.note(&session_id, &event);
            report(event);
        })
    };
    let hooks = SessionHooks::configured(&runtime.parts.hooks, &options.hooks);
    let request = Mutex::new(Some(request));
    let compaction = CompactionOptions {
        role: options.role,
        system_parts: parts,
        reasoning: options.reasoning,
        variant: options.variant.clone(),
        breaker: runtime.compaction.breaker.clone(),
        page_writer: Some(writer),
        take_request: Some(Arc::new(move || lock(&request).take())),
        hooks,
        language: language.map(SessionLanguage::for_run),
        approved_plan: Some(Arc::new(fl_policy::approved_plan)),
        ..CompactionOptions::new(
            options.provider.clone(),
            tools,
            &system,
            options.context,
            options.max_output_tokens,
            emit,
            context,
        )
    };
    let result = compact_context_if_needed(&history, &compaction).await?;
    if result.compacted {
        runtime.stable_tools.forget_texts();
    }
    if let Some(notice) = memory.and_then(|memory| memory.take_notice()) {
        history.push(Message::User(Box::new(UserMessage {
            content: notice.text.clone(),
            memory_references: Some(notice.references.clone()),
            ..UserMessage::default()
        })));
        report(EventKind::MemoryContext(notice));
    }
    Ok(result)
}

async fn translated_history(
    language: &dyn SessionLanguage,
    options: &SessionOptions,
    history: &ChatHistory,
) -> Result<TranslatedSystem> {
    prepare_history(language, "", "", history, true).await?;
    let parts = options.system_parts.as_deref().map(Vec::as_slice);
    language.system(&options.system, parts).await
}
