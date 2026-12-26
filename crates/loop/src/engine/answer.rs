//! What an answer means for the run.

use fl_base::Result;
use fl_base::strings::trim;
use fl_events::EventKind;
use fl_events::event::{MessageDisplay, MessageFinished, RunRole};
use fl_events::provider::StopReason;
use fl_ports::{DoneReport, LoopStop, ResponseFormat};
use fl_prompt::goal::{CompletionSignal, parse_completion_signal};
use fl_text::describe_repetition;

use super::tools::settle_unfulfilled;
use super::{Engine, Step};
use crate::goal::GoalMark;
use crate::notices::notify;
use crate::stream::{Answer, FoundLoop};

/// An answer without calls, as it is on screen.
pub(super) struct FinalText {
    pub text: String,
    pub stop: StopReason,
    /// Why the claim that the work is done was refused.
    pub issue: Option<String>,
    pub done: Option<DoneReport>,
}

impl Engine {
    /// Adds the answer to the history and goes on with its calls or its text.
    pub(super) async fn settle(
        &mut self,
        answer: Answer,
        before: Option<GoalMark>,
    ) -> Result<Step> {
        if let Some(found) = &answer.repetition {
            return Ok(self.settle_repetition(found));
        }
        let Answer {
            mut message,
            stop,
            display,
            speculative,
            repaired,
            counted_tokens,
            ..
        } = answer;
        self.context_tokens = counted_tokens;
        let completion = self.completion_of(&message.content, !message.tool_calls.is_empty(), stop);
        let issue = completion.as_ref().and_then(|_| self.guard());
        let accepted = completion.filter(|_| {
            let can_finish = self.pages.as_ref().is_none_or(|pages| pages.can_finish());
            issue.is_none() && can_finish && self.goal.remaining().is_empty()
        });
        let text = match (&issue, &accepted) {
            (Some(_), _) => String::new(),
            (None, Some(signal)) => shown(signal).to_owned(),
            (None, None) => message.content.clone(),
        };
        if let Some(issue) = &issue {
            // A Talker has no other way to learn why its answer did not reach the user.
            if self.options.base.role == Some(RunRole::Talker) {
                message.content.clone_from(issue);
            }
            self.emit(EventKind::MessageReset {
                reason: "completion_deferred".to_owned(),
            });
        }
        let done = accepted.as_ref().map(|signal| DoneReport {
            summary: if signal.summary.is_empty() {
                text.clone()
            } else {
                signal.summary.clone()
            },
            evidence: Vec::new(),
        });
        if let Some(done) = &done {
            self.goal.mark_done(done);
        }
        self.options.history.push(message.clone().into());
        self.emit(EventKind::MessageFinished(Box::new(MessageFinished {
            text: text.clone(),
            reasoning: message.reasoning,
            tool_calls: message.tool_calls.clone(),
            display: display
                .filter(|_| issue.is_none())
                .map(|display| localized(display, accepted.is_some())),
            provider_data: message.provider_data,
            complete: accepted.is_some().then_some(true),
            summary: accepted.map(|signal| signal.summary),
            ..MessageFinished::default()
        })));

        let calls = message.tool_calls;
        if self.is_cancelled() {
            if let Some(speculative) = &speculative {
                speculative.cancel_all();
            }
            settle_unfulfilled(&self.options.history, &calls, &[]);
            return Ok(self.end_with_text(LoopStop::Stopped));
        }
        if !calls.is_empty() {
            let is_cut = stop == StopReason::MaxTokens;
            if !is_cut {
                self.last_text = message.content;
            }
            self.execution.repaired = repaired;
            return self.run_tools(calls, is_cut, speculative).await;
        }
        let answer = FinalText {
            text,
            stop,
            issue,
            done,
        };
        self.settle_text(answer, before).await
    }

    /// The claim of an answer that the work is done.
    fn completion_of(
        &self,
        content: &str,
        has_calls: bool,
        stop: StopReason,
    ) -> Option<CompletionSignal> {
        let is_data = matches!(
            self.options.response_format,
            Some(ResponseFormat::Structured | ResponseFormat::Plain)
        );
        let host = self.options.base.tool_context.subagents.as_ref();
        let has_news = host.is_some_and(|host| host.inbox().pending());
        if is_data || has_news || has_calls || stop == StopReason::MaxTokens {
            return None;
        }
        Some(parse_completion_signal(content)).filter(|signal| signal.complete)
    }

    /// Drops an answer that repeats itself. The model hears of it once, then the run ends.
    fn settle_repetition(&mut self, (repetition, channel): &FoundLoop) -> Step {
        let detail = describe_repetition(repetition, *channel);
        self.emit(EventKind::MessageReset {
            reason: "repetition_loop".to_owned(),
        });
        let is_recovering = self.continuations.take_repetition();
        if is_recovering {
            let advice = fl_base::prompt!("loop/repetition-loop.md", trim);
            notify(&self.options, &format!("{detail}\n\n{advice}"));
        } else {
            self.goal.block(&detail);
        }
        self.finish_turn("repetition_loop");
        if is_recovering {
            Step::Next
        } else {
            self.end(LoopStop::End, detail)
        }
    }
}

/// The part of a finished answer the user reads.
fn shown(signal: &CompletionSignal) -> &str {
    if signal.text.is_empty() {
        &signal.summary
    } else {
        &signal.text
    }
}

fn localized(display: MessageDisplay, is_accepted: bool) -> MessageDisplay {
    if !is_accepted {
        return display;
    }
    let signal = parse_completion_signal(&display.text);
    MessageDisplay {
        text: shown(&signal).to_owned(),
        reasoning: display.reasoning,
        summary: Some(signal.summary),
    }
}

/// Whether a reader sees anything.
pub(super) fn is_visible(text: &str) -> bool {
    !trim(text).is_empty()
}
