//! What a chat was asked and what it answered, cut down to what names it.

use fl_base::strings::trim;
use fl_base::utf16;
use fl_events::event::{SessionStarted, TitleSource};
use fl_events::{Event, EventKind};
use fl_proto::actor::is_human;

const PART: usize = 400;
const PARTS: usize = 5;

/// What the title of a chat is made from.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TitleContext {
    pub prompts: Vec<String>,
    pub summaries: Vec<String>,
    /// The user named the chat, so the model leaves it.
    pub custom_title: bool,
}

/// The run that a message of a person started.
pub fn is_user_prompt_start(event: &Event) -> Option<&SessionStarted> {
    let EventKind::SessionStarted(run) = &event.kind else {
        return None;
    };
    (run.internal != Some(true)
        && run.resumed != Some(true)
        && run.continuation != Some(true)
        && is_human(run.actor)
        && !trim(&run.prompt).is_empty())
    .then_some(run)
}

fn cut(text: &str) -> String {
    utf16::head(trim(text), PART).to_owned()
}

/// Collects the context from the journal of a chat and the message that just started.
pub fn collect_title_context(events: &[&Event], current: &str) -> TitleContext {
    let mut context = TitleContext::default();
    for event in events {
        if let Some(run) = is_user_prompt_start(event) {
            context.prompts.push(cut(&run.prompt));
            continue;
        }
        let summary = match &event.kind {
            EventKind::SessionTitled {
                source: TitleSource::User,
                ..
            } => {
                context.custom_title = true;
                None
            }
            EventKind::MessageFinished(message) => Some(
                message
                    .display
                    .as_ref()
                    .and_then(|display| display.summary.as_deref())
                    .or(message.summary.as_deref())
                    .unwrap_or(&message.text),
            ),
            EventKind::ContextCompacted(compacted) => Some(
                compacted
                    .display_summary
                    .as_deref()
                    .unwrap_or(&compacted.summary),
            ),
            EventKind::SessionFinished { result } => Some(result.summary.as_str()),
            _ => None,
        };
        context
            .summaries
            .extend(summary.map(cut).filter(|text| !text.is_empty()));
    }
    let current = cut(current);
    if !current.is_empty() && context.prompts.last() != Some(&current) {
        context.prompts.push(current);
    }
    context
}

/// The message the title is asked with: the last prompts and summaries, numbered.
pub fn build_title_input(prompts: &[String], summaries: &[String]) -> String {
    let section = |heading: &str, items: &[String]| {
        let lines: Vec<String> = items[items.len().saturating_sub(PARTS)..]
            .iter()
            .enumerate()
            .map(|(at, text)| format!("{}. {text}", at + 1))
            .collect();
        (!lines.is_empty()).then(|| format!("{heading}:\n{}", lines.join("\n")))
    };
    [
        section("User prompts", prompts),
        section("Agent summaries", summaries),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n\n")
}
