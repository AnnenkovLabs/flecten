//! The logical page a history is in: its successful `context` calls are the durable record, and a
//! summary carries a page that a compaction interrupted.

use std::collections::HashMap;

use fl_events::page_command::{ActivePage, PageCommand, PageReport};
use fl_events::{AssistantMessage, Message, ToolMessage, UserMessage, Validate};

/// Where the work on pages stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageState {
    pub active: Option<ActivePage>,
    /// A finished or blocked page waits for its compaction.
    pub pending: bool,
    pub blocked: Option<PageReport>,
    /// The final answer the model prepared; gone once it is published.
    pub final_result: Option<String>,
    /// Something was done since the page began.
    pub dirty: bool,
}

/// The form in which the loop publishes the final result of a page.
pub fn published_page_result(text: &str) -> String {
    format!("<summary>{text}</summary>")
}

fn unnamed_page() -> ActivePage {
    ActivePage {
        title: "Current logical block".to_owned(),
        objective: "Complete and verify the current logical block.".to_owned(),
    }
}

/// The state after `messages`. `only_inspects` names the tools that leave a page untouched.
pub fn page_state(messages: &[Message], only_inspects: &dyn Fn(&str) -> bool) -> PageState {
    let mut reader = Reader {
        state: PageState::default(),
        commands: HashMap::new(),
        others: HashMap::new(),
        only_inspects,
    };
    for message in messages {
        match message {
            Message::User(turn) => reader.user(turn),
            Message::Assistant(turn) => reader.assistant(turn),
            Message::Tool(result) if result.is_error != Some(true) => reader.result(result),
            Message::Tool(_) => {}
        }
    }
    reader.state
}

struct Reader<'a> {
    state: PageState,
    commands: HashMap<&'a str, PageCommand>,
    others: HashMap<&'a str, &'a str>,
    only_inspects: &'a dyn Fn(&str) -> bool,
}

impl<'a> Reader<'a> {
    fn user(&mut self, turn: &UserMessage) {
        let Some(summary) = &turn.context_summary else {
            return;
        };
        let active = summary.active_page.clone();
        let result = summary
            .checkpoint
            .as_ref()
            .and_then(|page| page.final_result.clone());
        self.state = PageState {
            active: active.and_then(|mut page| page.validate("").is_ok().then_some(page)),
            final_result: result.filter(|text| !text.is_empty()),
            ..PageState::default()
        };
        self.commands.clear();
        self.others.clear();
    }

    fn assistant(&mut self, turn: &'a AssistantMessage) {
        // A published result is spent. Work after it must end with a result of its own.
        let published =
            |text: &String| turn.content == *text || turn.content == published_page_result(text);
        self.state.final_result.take_if(|text| published(text));
        for call in &turn.tool_calls {
            if call.name != "context" {
                self.others.insert(&call.id, &call.name);
            } else if let Ok(command) = PageCommand::parse(call.args.clone()) {
                self.commands.insert(&call.id, command);
            }
        }
    }

    fn result(&mut self, result: &'a ToolMessage) {
        let id = result.tool_call_id.as_str();
        if result.name != "context" {
            let name = self.others.remove(id).unwrap_or(&result.name);
            let neutral = matches!(name, "criterion" | "ask_talker" | "done" | "todo");
            if !neutral && !(self.only_inspects)(name) {
                self.state.dirty = true;
                self.state.active.get_or_insert_with(unnamed_page);
            }
            return;
        }
        let command = self.commands.remove(id);
        if self.state.pending {
            return;
        }
        match command {
            Some(PageCommand::Begin(page)) if self.state.active.is_none() || self.state.dirty => {
                self.state = PageState {
                    active: Some(page),
                    ..PageState::default()
                };
            }
            Some(
                PageCommand::Compact { final_result, .. }
                | PageCommand::Complete { final_result, .. },
            ) => {
                self.state = PageState {
                    pending: true,
                    final_result,
                    ..PageState::default()
                };
            }
            Some(PageCommand::Block(report)) => {
                let active = self.state.active.take().unwrap_or_else(unnamed_page);
                self.state = PageState {
                    active: Some(active),
                    pending: true,
                    blocked: Some(report),
                    ..PageState::default()
                };
            }
            _ => {}
        }
    }
}
