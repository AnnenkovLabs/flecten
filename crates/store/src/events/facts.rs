//! What the list of chats needs from an event. The live index and the scan of a journal apply the
//! same facts, so both tell the same about a chat.

use fl_base::redact::redact;
use fl_base::strings::trim;
use fl_base::utf16;
use fl_events::event::TitleSource;
use fl_events::storage::{AttentionAcceptance, SessionAttention, SessionSummary};
use fl_events::{Event, EventKind, RunStopReason};
use fl_proto::worker_assignment::WorkerPhase;
use fl_proto_services::chats::StartedBy;

/// The longest title in UTF-16 units.
const MAX_TITLE: usize = 72;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Fact {
    Started(Box<Start>),
    Titled { title: String, source: TitleSource },
    Finished { reason: RunStopReason, tokens: u64 },
    Interrupted,
    Message,
    Accepted(Option<AttentionAcceptance>),
    Waiting(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Start {
    /// With credentials masked.
    pub prompt: String,
    pub internal: bool,
    /// The prompt is not a new request of the user.
    pub repeats: bool,
    pub started_by: Option<StartedBy>,
}

impl Fact {
    pub fn of(event: &Event) -> Option<Self> {
        Some(match &event.kind {
            EventKind::SessionStarted(started) => {
                let internal = started.internal == Some(true);
                Self::Started(Box::new(Start {
                    prompt: redact(&started.prompt).into_owned(),
                    internal,
                    repeats: internal
                        || started.resumed == Some(true)
                        || started.continuation == Some(true),
                    started_by: started.started_by.clone(),
                }))
            }
            EventKind::SessionTitled { title, source } => Self::Titled {
                title: clean_title(title),
                source: *source,
            },
            EventKind::SessionFinished { result } => Self::Finished {
                reason: result.stop_reason,
                tokens: result.usage.input.saturating_add(result.usage.output),
            },
            EventKind::RunInterrupted { .. } => Self::Interrupted,
            EventKind::MessageFinished(_) => Self::Message,
            EventKind::WorkerAcceptance { acceptance } => Self::Accepted(match acceptance.phase {
                WorkerPhase::Accepted => Some(AttentionAcceptance::Accepted),
                WorkerPhase::Stopped => Some(AttentionAcceptance::Stopped),
                _ => None,
            }),
            EventKind::SessionState { state } => Self::Waiting(
                !state.approvals.is_empty()
                    || state
                        .questions
                        .as_ref()
                        .is_some_and(|open| !open.is_empty()),
            ),
            _ => return None,
        })
    }

    /// Changes everything but the times of `summary`.
    pub fn apply(&self, summary: &mut SessionSummary) {
        match self {
            Self::Started(start) => {
                summary.running = Some(true);
                summary.interrupted = None;
                summary.stop_reason = None;
                if !start.repeats {
                    summary.last_prompt.clone_from(&start.prompt);
                }
            }
            Self::Titled { title, source } => {
                let by_user = *source == TitleSource::User;
                if !title.is_empty() && (by_user || summary.custom_title != Some(true)) {
                    summary.title.clone_from(title);
                    if by_user {
                        summary.custom_title = Some(true);
                    }
                }
            }
            Self::Finished { reason, tokens } => {
                summary.running = Some(false);
                summary.interrupted = None;
                summary.stop_reason = Some(*reason);
                summary.tokens = Some(summary.tokens.unwrap_or(0).saturating_add(*tokens));
            }
            Self::Interrupted => {
                summary.running = Some(false);
                summary.interrupted = Some(true);
            }
            Self::Message => summary.message_count += 1,
            Self::Accepted(_) | Self::Waiting(_) => {}
        }
        if let Some(attention) = &mut summary.attention {
            self.apply_attention(attention);
        }
    }

    pub fn apply_attention(&self, attention: &mut SessionAttention) {
        match self {
            Self::Started(start) if !start.internal => attention.acceptance = None,
            Self::Accepted(acceptance) => attention.acceptance = *acceptance,
            Self::Waiting(waiting) => attention.waiting = *waiting,
            _ => {}
        }
    }
}

/// Changes what a chat waits for by one more event.
pub fn apply_attention(attention: &mut SessionAttention, event: &Event) {
    if let Some(fact) = Fact::of(event) {
        fact.apply_attention(attention);
    }
}

/// A title without credentials and outer space, cut to fit.
pub(crate) fn clean_title(title: &str) -> String {
    utf16::head(&redact(trim(title)), MAX_TITLE).to_owned()
}

/// The title of a chat nobody named: the first line of its prompt.
pub(crate) fn title_from_prompt(prompt: &str, id: &str) -> String {
    let first = prompt.split('\n').next().unwrap_or_default();
    match utf16::head(trim(first), MAX_TITLE) {
        "" => id.to_owned(),
        title => title.to_owned(),
    }
}

/// The start of a chat as its first event tells it.
pub(crate) fn new_summary(
    id: &str,
    project: &str,
    start: &Start,
    created_at: &str,
) -> SessionSummary {
    SessionSummary {
        id: id.to_owned(),
        title: title_from_prompt(&start.prompt, id),
        custom_title: None,
        project: project.to_owned(),
        created_at: created_at.to_owned(),
        updated_at: created_at.to_owned(),
        stop_reason: None,
        running: None,
        interrupted: None,
        message_count: 0,
        tokens: Some(0),
        last_prompt: start.prompt.clone(),
        started_by: start.started_by.clone(),
        attention: Some(SessionAttention {
            waiting: false,
            acceptance: None,
        }),
        moved: None,
    }
}
