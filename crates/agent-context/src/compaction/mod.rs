//! Keeps a conversation inside the window of the model.
//!
//! From cheap to expensive: each new tool result gets its share of the room, older results become
//! previews, the pages before the current one are summarized, a long page is cut inside. A breaker
//! stops automatic compaction after three failures in a row.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::{
    CompactServiceInput, CompactServiceOutput, HarnessService, ServiceCall, ServiceLive,
    ServiceNext, ServiceReply, Services,
};
use fl_proto::compaction::CompactionReason;
use serde::Deserialize;

use crate::history::ChatHistory;
use crate::options::{CompactionOptions, CompactionResult};

mod commit;
mod cut;
mod frame;
mod ladder;
pub(crate) mod life;
mod passes;
mod summarize;

pub use cut::compactable;
use life::CompactionLife;

/// Compacts the conversation when it needs it or somebody asked; otherwise only measures it.
/// Fails when it cannot be made to fit.
pub fn compact_context_if_needed<'a>(
    history: &'a ChatHistory,
    options: &'a CompactionOptions,
) -> BoxFuture<'a, Result<CompactionResult>> {
    Box::pin(async move {
        // A graceful stop ends the run anyway, so it cancels a running summary too.
        let scoped = CompactionOptions {
            signal: options.summary_signal(),
            stop_signal: None,
            ..options.clone()
        };
        let life = CompactionLife::new(options.emit.clone());
        let result = match &options.tool_context.services {
            Some(services) if services.has(HarnessService::Compact.as_str()) => {
                through_modules(&**services, history, &scoped, &life).await
            }
            _ => ladder::run(history, &scoped, &life).await,
        };
        let stopped = scoped.signal.is_aborted();
        match &result {
            _ if stopped => life.end(CompactionReason::Aborted, None),
            Ok(result) if result.compacted => life.end(CompactionReason::Trimmed, None),
            Ok(result) => {
                let reason = result.reason.unwrap_or(CompactionReason::NothingToCompact);
                life.end(reason, None);
            }
            Err(error) => life.end(CompactionReason::Error, Some(&error.message)),
        }
        result
    })
}

/// The compaction as a service, which modules may change or replace.
async fn through_modules(
    services: &dyn Services,
    history: &ChatHistory,
    options: &CompactionOptions,
    life: &CompactionLife,
) -> Result<CompactionResult> {
    let input = CompactServiceInput {
        messages: history.messages().to_vec(),
        role: options.role,
        system: options.system.to_string(),
        tools: options.tools.specs(),
        context_window: options.limits.window,
        working_set_tokens: options.limits.working_set_tokens,
        reserve_tokens: options.limits.reserve,
    };
    let live = ServiceLive {
        context: Some(options.tool_context.clone()),
        provider: Some(options.provider.clone()),
        emit: Some(options.emit.clone()),
        ..ServiceLive::default()
    };
    let call = ServiceCall::new(
        HarnessService::Compact,
        serde_json::to_value(&input)?,
        options.signal.clone(),
        live,
    );
    let own_step = own_step(history.clone(), options.clone(), life.clone());
    let reply = services.invoke(call, Some(own_step)).await?.into_value()?;
    let output = CompactServiceOutput::deserialize(reply)
        .map_err(|error| Error::invalid(format!("harness.compact answered wrongly: {error}")))?;
    if output.messages != *history.messages() {
        history.replace(output.messages);
    }
    let known = |name: String| {
        let reasons = CompactionReason::ALL.iter().copied();
        reasons.into_iter().find(|reason| reason.as_str() == name)
    };
    Ok(CompactionResult {
        compacted: output.compacted,
        used: output.used,
        reason: output.reason.and_then(known),
    })
}

/// The built-in compaction below the modules; it works with what the last of them passes on.
fn own_step(history: ChatHistory, options: CompactionOptions, life: CompactionLife) -> ServiceNext {
    Arc::new(move |call| {
        let (history, options, life) = (history.clone(), options.clone(), life.clone());
        Box::pin(async move {
            let input = CompactServiceInput::deserialize(call.input)?;
            if input.messages != *history.messages() {
                history.replace(input.messages);
            }
            let mut scoped = CompactionOptions {
                signal: Abort::any(&[options.signal.clone(), call.signal]),
                emit: call.live.emit.unwrap_or_else(|| options.emit.clone()),
                ..options
            };
            scoped.limits.window = input.context_window;
            scoped.limits.working_set_tokens = input.working_set_tokens;
            scoped.limits.reserve = input.reserve_tokens;
            let result = ladder::run(&history, &scoped, &life).await?;
            Ok(ServiceReply::Value(serde_json::to_value(
                CompactServiceOutput {
                    compacted: result.compacted,
                    used: result.used,
                    reason: result.reason.map(|reason| reason.as_str().to_owned()),
                    messages: history.messages().to_vec(),
                },
            )?))
        })
    })
}
