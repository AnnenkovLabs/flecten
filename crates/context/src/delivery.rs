//! Hands what modules and skills have for the model to its next turn. Only ever appended: neither
//! an update nor a deactivation edits earlier messages or tools, so the cached prefix stays intact.

use fl_base::{Abort, BoxFuture, Error, Result, codes, json};
use fl_events::event::NoticeApplied;
use fl_events::{EventKind, Message, UserMessage};
use fl_ports::{EventSink, ModuleSessionPort, SkillSessionPort, ToolRegistry};

use crate::{PROFILE_4, estimate_tokens};

/// Tokens kept free beside the reserve for the answer.
const MARGIN: u64 = 1_024;
/// One delivery may use this share of the context; larger skills stay loadable by name.
const SKILL_SHARE: f64 = 0.15;

/// The turn that is about to start.
#[derive(Clone, Copy)]
pub struct NextTurn<'a> {
    pub session_id: &'a str,
    pub system: &'a str,
    pub tools: &'a dyn ToolRegistry,
    pub context_window: u64,
    pub working_set_tokens: Option<u64>,
    pub reserve_tokens: u64,
    pub signal: &'a Abort,
    pub emit: &'a EventSink,
}

/// A message for the end of the history and the event that tells about it.
pub struct Delivered {
    pub message: Message,
    pub notice: EventKind,
}

/// The text of the active modules. Fails with `CONTEXT_OVERFLOW` when it does not fit.
pub fn module_delivery<'a>(
    modules: &'a dyn ModuleSessionPort,
    messages: &'a [Message],
    turn: NextTurn<'a>,
) -> BoxFuture<'a, Result<Option<Delivered>>> {
    Box::pin(async move {
        let ready = modules.before_turn(turn.session_id, messages, turn.signal.clone());
        let Some(delivery) = ready.await? else {
            return Ok(None);
        };
        let tools = serde_json::to_value(turn.tools.specs())
            .map_err(|error| Error::internal(error.to_string()))?;
        let prefix = [turn.system, &delivery.text, &json::stringify(&tools)].concat();
        let required = estimate_tokens(&prefix, PROFILE_4).tokens;
        if required + turn.reserve_tokens + MARGIN >= turn.context_window {
            return Err(Error::new(
                codes::CONTEXT_OVERFLOW,
                "Active module instructions do not fit this model's context. Deactivate modules or use a larger context window.",
            ));
        }
        let message = UserMessage {
            content: delivery.text.clone(),
            synthetic: true,
            module_references: Some(delivery.references.clone()),
            ..UserMessage::default()
        };
        let notice = NoticeApplied {
            text: delivery.text,
            module_references: Some(delivery.references),
            ..NoticeApplied::default()
        };
        Ok(Some(Delivered::new(message, notice)))
    })
}

/// The skills that became ready, also in the middle of a run.
pub fn skill_delivery<'a>(
    skills: &'a dyn SkillSessionPort,
    messages: &'a [Message],
    turn: NextTurn<'a>,
) -> BoxFuture<'a, Result<Option<Delivered>>> {
    Box::pin(async move {
        let window = turn
            .working_set_tokens
            .unwrap_or(u64::MAX)
            .min(turn.context_window);
        let budget = (window as f64 * SKILL_SHARE).floor() as usize;
        let ready = skills.before_turn(turn.session_id, messages, budget);
        let Some(delivery) = ready.await? else {
            return Ok(None);
        };
        let message = UserMessage {
            content: delivery.text.clone(),
            synthetic: true,
            skill_references: Some(delivery.references.clone()),
            ..UserMessage::default()
        };
        let notice = NoticeApplied {
            text: delivery.text,
            skill_references: Some(delivery.references),
            ..NoticeApplied::default()
        };
        Ok(Some(Delivered::new(message, notice)))
    })
}

impl Delivered {
    fn new(message: UserMessage, notice: NoticeApplied) -> Self {
        Self {
            message: Message::User(Box::new(message)),
            notice: EventKind::NoticeApplied(Box::new(notice)),
        }
    }

    fn append(self, messages: &mut Vec<Message>, emit: &EventSink) {
        messages.push(self.message);
        emit(self.notice);
    }
}

/// Adds the text of the active modules to `messages`.
pub fn deliver_modules<'a>(
    modules: &'a dyn ModuleSessionPort,
    messages: &'a mut Vec<Message>,
    turn: NextTurn<'a>,
) -> BoxFuture<'a, Result<()>> {
    Box::pin(async move {
        if let Some(delivered) = module_delivery(modules, messages, turn).await? {
            delivered.append(messages, turn.emit);
        }
        Ok(())
    })
}

/// Adds the skills that became ready to `messages`.
pub fn deliver_skills<'a>(
    skills: &'a dyn SkillSessionPort,
    messages: &'a mut Vec<Message>,
    turn: NextTurn<'a>,
) -> BoxFuture<'a, Result<()>> {
    Box::pin(async move {
        if let Some(delivered) = skill_delivery(skills, messages, turn).await? {
            delivered.append(messages, turn.emit);
        }
        Ok(())
    })
}
