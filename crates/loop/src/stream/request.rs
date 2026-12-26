//! Builds the request for the next answer.
//!
//! The history only ever grows at its end, so the cached start of the request stays the same. What
//! belongs to one request alone, such as terms and a correction, stands behind it.

use std::sync::Arc;

use fl_agent_context::{
    LoopOptions, context_estimate, effective_working_set_limit, vision_messages,
};
use fl_base::Result;
use fl_context::{PROFILE_4, estimate_messages, split_system_parts};
use fl_events::event::UsageSource;
use fl_events::memory_command::MemoryDelivery;
use fl_events::provider::ModelRequest;
use fl_events::{EventKind, Message, UserMessage};
use fl_ports::{EventSink, MemoryRuntime, TOOL_NAME_ALIASES};

use crate::recovery::Repair;

/// Kept free beside the terms and the memory of a request.
const ROOM_MARGIN: u64 = 160;
/// Tokens the memory of one request may take.
const MEMORY_ROOM: u64 = 1200;

pub(super) struct PreparedRequest {
    pub request: ModelRequest,
    /// Tokens of what the history does not keep.
    pub ephemeral_tokens: u64,
    /// Memory that was added to the history for this request.
    pub memory: Option<Message>,
}

fn tokens_of(message: &Message) -> u64 {
    estimate_messages(std::slice::from_ref(message), PROFILE_4).tokens
}

/// The history without the refused calls that a repair leaves out.
fn kept<'a>(messages: &'a [Message], repair: Option<&Repair>) -> &'a [Message] {
    let omitted = repair.map_or(0, |repair| repair.omit);
    &messages[..messages.len().saturating_sub(omitted)]
}

fn memory_message(delivery: &MemoryDelivery) -> Message {
    UserMessage {
        content: delivery.text.clone(),
        synthetic: true,
        memory_references: Some(delivery.references.clone()),
        ..UserMessage::default()
    }
    .into()
}

/// The terms the words of the user need and the news of the memory, as far as there is room.
async fn additions(
    options: &LoopOptions,
    repair: Option<&Repair>,
    repair_tokens: u64,
) -> (Option<Message>, Option<MemoryDelivery>) {
    if options.dictionary.is_none() && options.memory.is_none() {
        return (None, None);
    }
    let base = &options.base;
    let limits = base.limits;
    let used = {
        let messages = options.history.messages();
        context_estimate(&base.system, kept(&messages, repair), &*base.tools)
    };
    let room =
        effective_working_set_limit(limits.window, limits.reserve, limits.working_set_tokens)
            .saturating_sub(used + repair_tokens + ROOM_MARGIN);
    let terms = match &options.dictionary {
        Some(dictionary) => dictionary.lock().await.delivery(room).await,
        None => None,
    };
    let room = room.saturating_sub(terms.as_ref().map_or(0, tokens_of));
    let memory = match &options.memory {
        Some(memory) => memory.refresh(room.min(MEMORY_ROOM) as usize).await,
        None => None,
    };
    (terms, memory)
}

/// Builds the request. `announced` is the memory that a failed attempt already told about.
pub(super) async fn prepare(
    options: &LoopOptions,
    repair: Option<&Repair>,
    announced: &mut Option<Message>,
    emit: &EventSink,
) -> Result<PreparedRequest> {
    let base = &options.base;
    let limits = base.limits;
    let repair_tokens = repair.map_or(0, |repair| tokens_of(&repair.notice));
    let (terms, delivery) = additions(options, repair, repair_tokens).await;
    let memory = delivery.as_ref().map(memory_message);
    if let (Some(delivery), Some(message)) = (delivery, &memory) {
        options.history.push(message.clone());
        // The journal has it once, although the attempt that brought it may have failed.
        if announced.as_ref() != Some(message) {
            emit(EventKind::MemoryContext(delivery));
            *announced = Some(message.clone());
        }
    }
    let terms = terms.map(ephemeral);
    let ephemeral_tokens = terms.as_ref().map_or(0, tokens_of) + repair_tokens;
    let history = options.history.messages();
    let has_additions = terms.is_some() || repair.is_some();
    let messages = if has_additions {
        // The memory of this request stands behind the calls that are left out.
        let end = history.len() - usize::from(memory.is_some());
        let mut messages = kept(&history[..end], repair).to_vec();
        messages.extend_from_slice(&history[end..]);
        messages.extend(terms);
        messages.extend(repair.map(|repair| repair.notice.clone()));
        Arc::new(messages)
    } else {
        history
    };
    if has_additions {
        emit(EventKind::ContextUsage {
            used: context_estimate(&base.system, &messages, &*base.tools),
            window: limits.window,
            reserve: limits.reserve,
            source: UsageSource::Estimate,
        });
    }
    let inspect = base.tool_context.inspect_image.as_ref();
    let messages = vision_messages(&messages, inspect, &base.signal).await?;
    let estimate = context_estimate(&base.system, &messages, &*base.tools);
    let lasting = estimate.saturating_sub(ephemeral_tokens);
    let counted = match repair {
        // The count of the provider was made for the longer history.
        Some(repair) if repair.omit > 0 => lasting,
        _ => options.history.calibrated_estimate(lasting),
    };
    let used = estimate.max(counted + ephemeral_tokens);
    let system = split_system_parts(&base.system, &base.system_parts);
    let waiting = base.tools.waiting_specs();
    let session = &base.tool_context.session_id;
    let aliases = TOOL_NAME_ALIASES.iter();
    let request = ModelRequest {
        model: base.provider.model().to_owned(),
        system: system.static_text,
        system_dynamic: Some(system.dynamic_text).filter(|text| !text.is_empty()),
        messages,
        tools: Arc::new(base.tools.specs()),
        deferred_tools: Some(waiting).filter(|waiting| !waiting.is_empty()),
        tool_aliases: Some(
            aliases
                .map(|(alias, tool)| ((*alias).to_owned(), (*tool).to_owned()))
                .collect(),
        ),
        max_tokens: base
            .max_tokens
            .min(limits.window.saturating_sub(used))
            .max(1),
        reasoning: base.reasoning,
        variant: base.variant.clone(),
        parallel_tool_calls: Some(
            options.parallel_tools && !repair.is_some_and(|repair| repair.single_step),
        ),
        prompt_cache_key: (!session.is_empty()).then(|| format!("flecten:{session}")),
        ..ModelRequest::default()
    };
    Ok(PreparedRequest {
        request,
        ephemeral_tokens,
        memory,
    })
}

fn ephemeral(message: Message) -> Message {
    match message {
        Message::User(mut message) => {
            message.ephemeral = true;
            Message::User(message)
        }
        other => other,
    }
}

/// Takes the memory of a failed request out of the history again, so that the refused calls before
/// it still count as the last ones.
pub(super) fn take_back(options: &LoopOptions, memory: Option<&Message>) {
    let mut history = options.history.edit();
    if memory.is_some() && history.last() == memory {
        history.pop();
    }
}
