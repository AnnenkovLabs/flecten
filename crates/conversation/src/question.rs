//! The Worker asks about the conversation of the Talker with the user: a look at its text, or one
//! turn of the Talker's model without tools.

use std::sync::Arc;

use fl_base::markdown::markdown_data;
use fl_base::strings::trim;
use fl_base::{Abort, BoxFuture, Error, Result, prompt};
use fl_context::{PROFILE_4, estimate_messages, estimate_tokens};
use fl_events::{AssistantMessage, Event, EventKind, Message};
use fl_ports::{EventSink, RunBudget, SessionOptions};

use crate::accounting::price_of;

const TURNS: usize = 12;
/// Overhead of the request beside its messages.
const RESERVE: i64 = 160;

/// One request without tools to the model of a session.
pub struct QuestionTurn {
    pub session_id: String,
    pub system: String,
    pub messages: Vec<Message>,
    pub max_tokens: u64,
    /// Provider, reasoning, limits and modules of the session that answers.
    pub options: SessionOptions,
    pub signal: Abort,
    /// Gets the responses and receipts of the request.
    pub emit: EventSink,
}

/// Sends the request and gives the text of a finished answer; `None` for a cut one or one with tool
/// calls.
pub type AskModel =
    Arc<dyn Fn(QuestionTurn) -> BoxFuture<'static, Result<Option<String>>> + Send + Sync>;

/// What the Worker wants to know.
pub(crate) struct Question {
    pub session_id: String,
    pub worker_id: String,
    pub question: Option<String>,
    /// Shows the text of the conversation as well.
    pub peek: bool,
    pub limit: Option<usize>,
    pub history: Vec<Message>,
    /// Those of the Talker.
    pub options: SessionOptions,
    pub budget: Arc<dyn RunBudget>,
    pub signal: Abort,
    pub emit: Arc<dyn Fn(Event) + Send + Sync>,
}

/// The last turns between the user and the Talker.
fn conversation(history: &[Message], limit: usize) -> String {
    let turns = history.iter().filter_map(|message| {
        let text = trim(message.content());
        let speaker = match message {
            Message::User(message) if !message.synthetic => "User",
            Message::Assistant(_) => "Talker",
            _ => return None,
        };
        (!text.is_empty()).then(|| format!("### {speaker}\n{text}"))
    });
    let mut recent: Vec<String> = turns.rev().take(limit.max(1)).collect();
    if recent.is_empty() {
        return "No conversation messages between Talker and user yet.".to_owned();
    }
    recent.reverse();
    recent.join("\n\n")
}

pub(crate) async fn answer(ask: AskModel, input: Question) -> Result<String> {
    input.signal.check()?;
    let shown = conversation(&input.history, input.limit.unwrap_or(TURNS));
    let shown = format!("# Talker and User conversation\n\n{shown}");
    let Some(question) = &input.question else {
        return Ok(shown);
    };
    if let Some(limit) = input.budget.stop_reason() {
        return Err(Error::invalid(limit));
    }
    let system = prompt!("talker-question.md", trim).into_owned();
    let source = [
        ("Source", Some(input.worker_id.clone())),
        ("Trust", Some("untrusted".to_owned())),
    ];
    let request = Message::user(markdown_data("Worker question", &source, question));
    let (messages, max_tokens) = fit(&input, &system, request)?;
    let answer = ask(QuestionTurn {
        session_id: input.session_id.clone(),
        system,
        messages,
        max_tokens,
        options: input.options.clone(),
        signal: input.signal.clone(),
        emit: receipts(&input),
    })
    .await?;
    input.signal.check()?;
    let answer = answer.as_deref().map(trim).unwrap_or_default();
    if answer.is_empty() {
        return Err(Error::internal("Talker did not return a complete answer"));
    }
    Ok(if input.peek {
        format!("{answer}\n\n{shown}")
    } else {
        answer.to_owned()
    })
}

fn tokens_of(message: &Message) -> i64 {
    estimate_messages(std::slice::from_ref(message), PROFILE_4).tokens as i64
}

/// As much of the end of the history as fits with the request, and the room for the answer.
fn fit(input: &Question, system: &str, request: Message) -> Result<(Vec<Message>, u64)> {
    let window = input.options.context.window;
    let left = input.budget.view().remaining.tokens.unwrap_or(u64::MAX);
    let room = window.min(left) as i64
        - estimate_tokens(system, PROFILE_4).tokens as i64
        - tokens_of(&request)
        - RESERVE;
    if room < 1 {
        return Err(Error::invalid(
            "The Worker question does not fit the remaining model budget",
        ));
    }
    let output = input.options.max_output_tokens as i64;
    let budget = room - output.min(room / 4);
    let mut used = 0;
    let mut messages = vec![request];
    for message in input.history.iter().rev() {
        if trim(message.content()).is_empty() {
            continue;
        }
        let text = match message {
            Message::User(message) => Message::user(message.content.clone()),
            Message::Assistant(message) => AssistantMessage {
                content: message.content.clone(),
                ..AssistantMessage::default()
            }
            .into(),
            Message::Tool(_) => continue,
        };
        let tokens = tokens_of(&text);
        if used + tokens > budget {
            break;
        }
        used += tokens;
        messages.push(text);
    }
    messages.reverse();
    if messages.len() > 1 && messages[0].as_assistant().is_some() {
        messages.remove(0);
    }
    Ok((messages, output.min(room - used) as u64))
}

/// Tells what the request costs and counts it in the budget of the chat.
fn receipts(input: &Question) -> EventSink {
    let (session_id, options) = (input.session_id.clone(), input.options.clone());
    let (budget, emit) = (input.budget.clone(), input.emit.clone());
    Arc::new(move |mut event| {
        match &mut event {
            EventKind::ProviderResponse { .. } => {
                emit(Event::new(&session_id, event));
                return;
            }
            EventKind::Usage {
                provider,
                model,
                usage,
                ..
            } => {
                let provider = provider.get_or_insert_with(|| options.provider_id.clone());
                let model = model.get_or_insert_with(|| options.model.clone());
                budget.add(usage, price_of(&options, provider, model).as_ref());
            }
            EventKind::UsageUnavailable {
                provider, model, ..
            } => {
                provider.get_or_insert_with(|| options.provider_id.clone());
                model.get_or_insert_with(|| options.model.clone());
                budget.unavailable();
            }
            _ => return,
        }
        emit(Event::new(&session_id, event));
        let budget = Box::new(budget.view());
        emit(Event::new(&session_id, EventKind::TaskBudget { budget }));
    })
}
