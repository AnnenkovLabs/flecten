//! Asks again after an answer that could not be used.
//!
//! Only the executor can say that arguments were refused before anything ran. Errors of tools,
//! cancelled or refused calls and failed writes never lead to a repeated step.

use fl_base::error::codes;
use fl_base::strings::fill;
use fl_base::{Error, Result, prompt, utf16};
use fl_events::provider::ToolSchema;
use fl_events::{Message, UserMessage};
use fl_provider_wire::OutputIssue;
use fl_tool_exec::FinishedCall;

/// A longer list of tools is left out: the request has their definitions anyway.
const MAX_TOOL_LIST: usize = 1024;
/// Rounds of refused calls in a row after which the run ends.
const MAX_ROUNDS: usize = 2;

/// How the next request differs from the history.
#[derive(Debug, Clone, PartialEq)]
pub struct Repair {
    /// Messages at the end that the request leaves out; the history keeps them.
    pub omit: usize,
    /// One call at most, started only when the answer is complete.
    pub single_step: bool,
    /// What the model is told, in this request only.
    pub notice: Message,
}

fn guidance(issue: Option<OutputIssue>, tools: &[ToolSchema], single_step: bool) -> String {
    if tools.is_empty() {
        return prompt!("loop/repair-no-tools.md", trim).to_string();
    }
    let has_no_answer = matches!(
        issue,
        Some(OutputIssue::ReasoningOnly | OutputIssue::EmptyCompletion | OutputIssue::EmptyBody)
    );
    let mut parts = vec![if has_no_answer {
        prompt!("loop/repair-empty.md", trim).to_string()
    } else {
        prompt!("loop/repair-tool-call.md", trim).to_string()
    }];
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    let names = names.join(", ");
    if utf16::len(&names) <= MAX_TOOL_LIST {
        let text = prompt!("loop/repair-available.md", trim);
        parts.push(fill(&text, &[("tools", &names)]).into_owned());
    }
    if single_step {
        parts.push(prompt!("loop/repair-single-step.md", trim).to_string());
    }
    parts.join("\n\n")
}

/// Counts the rounds of refused calls at the end of the history.
#[derive(Default)]
pub(crate) struct OutputRecovery {
    /// The refused calls with their results, as long as nothing came after them.
    tail: Vec<Message>,
    rounds: usize,
}

impl OutputRecovery {
    /// Takes the results of an answer whose messages are the last ones of the history.
    pub fn observe(&mut self, messages: &[Message], results: &[FinishedCall]) {
        let start = messages.len().checked_sub(results.len() + 1);
        let is_refused = !results.is_empty() && results.iter().all(|call| call.rejected_input);
        let start = start.filter(|start| {
            is_refused
                && messages[*start]
                    .as_assistant()
                    .is_some_and(|answer| answer.tool_calls.len() == results.len())
        });
        let Some(start) = start else {
            *self = Self::default();
            return;
        };
        self.forget_unless_last(&messages[..start]);
        self.tail.extend_from_slice(&messages[start..]);
        self.rounds += 1;
    }

    fn forget_unless_last(&mut self, messages: &[Message]) {
        if !messages.ends_with(&self.tail) {
            *self = Self::default();
        }
    }

    /// What the next request changes. `issue` is what was wrong with the answer before, `attempts`
    /// how often this step was repaired. Fails once the model cannot correct its calls.
    pub fn request(
        &mut self,
        messages: &[Message],
        tools: impl FnOnce() -> Vec<ToolSchema>,
        issue: Option<OutputIssue>,
        attempts: usize,
    ) -> Result<Option<Repair>> {
        self.forget_unless_last(messages);
        if self.rounds > MAX_ROUNDS {
            return Err(Error::new(
                codes::PROVIDER_FAILED,
                "Tool input validation failed on three consecutive steps. No calls from these steps ran.",
            ));
        }
        if issue.is_none() && self.rounds == 0 {
            return Ok(None);
        }
        let single_step = self.rounds >= MAX_ROUNDS || attempts >= MAX_ROUNDS;
        let guidance = guidance(issue, &tools(), single_step);
        let text = prompt!("loop/repair-output.md", trim);
        Ok(Some(Repair {
            omit: if single_step { self.tail.len() } else { 0 },
            single_step,
            notice: UserMessage {
                content: fill(&text, &[("guidance", &guidance)]).into_owned(),
                synthetic: true,
                ephemeral: true,
                ..UserMessage::default()
            }
            .into(),
        }))
    }
}
