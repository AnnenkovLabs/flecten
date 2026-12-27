//! Ties every word of the user to the work around it. Words open an episode with the steps that led
//! to them, and the steps that follow close it. A calm edit counts as much as a complaint.

use std::collections::{HashMap, VecDeque};

use fl_base::redact::redact;
use fl_base::strings::trim;
use fl_base::utf16;
use fl_proto::question::{PendingQuestion, QuestionResolution, QuestionStatus};
use fl_proto_services::twin::TwinEpisode;
use fl_twin_data::{clip_words, finished_step, work_summary};
use serde_json::Value;

const STEPS: usize = 200;
const FIELD_LIMIT: usize = 4000;
const REPLY_LIMIT: usize = 1200;

#[derive(Debug, Default)]
pub(super) struct Recorder {
    questions: HashMap<String, PendingQuestion>,
    steps: VecDeque<String>,
    /// The last answer of the agent.
    reply: String,
    /// The agent answered since the last words of the user.
    spoke: bool,
    /// Episodes that wait for what comes after the words.
    open: Vec<TwinEpisode>,
}

/// What was asked, what else was offered and what the user picked: a choice is taste without a word
/// about it.
fn answer_text(question: &PendingQuestion, resolution: &QuestionResolution) -> String {
    let mut lines = Vec::new();
    for item in &question.questions {
        let mut answers = resolution.answers.iter().rev();
        let answer = answers.find(|answer| answer.id == item.id);
        let mut chosen: Vec<&str> = Vec::new();
        if let Some(answer) = answer {
            chosen.extend(answer.values.iter().map(String::as_str));
            let custom = answer.custom_text.as_deref();
            chosen.extend(custom.filter(|text| !text.is_empty()));
        }
        if chosen.is_empty() {
            continue;
        }
        lines.push(format!("Asked: {}", item.question));
        lines.push(format!("I chose: {}", chosen.join(", ")));
        let labels = item.options.iter().map(|option| option.label.as_str());
        let others: Vec<&str> = labels.filter(|label| !chosen.contains(label)).collect();
        if !others.is_empty() {
            lines.push(format!("Over: {}", others.join(", ")));
        }
    }
    if let Some(note) = resolution.note.as_ref().filter(|note| !note.is_empty()) {
        lines.push(format!("I added: {note}"));
    }
    lines.join("\n")
}

fn present(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

impl Recorder {
    fn work(&mut self) -> String {
        work_summary(self.steps.make_contiguous())
    }

    /// Takes in words of the user and gives the episodes they close.
    pub fn human(&mut self, session_id: &str, text: &str) -> Vec<TwinEpisode> {
        let closed = self.finish();
        let before = self.work();
        if !trim(text).is_empty() {
            self.open.push(TwinEpisode {
                session_id: session_id.to_owned(),
                // Masked before the cut, which could leave half of a key unknown.
                text: clip_words(&redact(text)),
                before: present(&before),
                after: None,
                preceding_assistant: present(utf16::tail(&self.reply, FIELD_LIMIT)),
                reference: Some(format!("session:{session_id}")),
            });
        }
        self.steps.clear();
        self.spoke = false;
        closed
    }

    pub fn step(&mut self, name: &str, args: &Value, is_ok: bool) {
        if self.steps.len() == STEPS {
            self.steps.pop_front();
        }
        self.steps.push_back(finished_step(name, args, is_ok));
    }

    pub fn reply(&mut self, text: &str) {
        text.clone_into(&mut self.reply);
        self.spoke = true;
    }

    pub fn asked(&mut self, question: &PendingQuestion) {
        self.questions.insert(question.id.clone(), question.clone());
    }

    /// Takes in an answer as words of the user.
    pub fn answered(
        &mut self,
        session_id: &str,
        resolution: &QuestionResolution,
    ) -> Vec<TwinEpisode> {
        let question = self.questions.remove(&resolution.id);
        let question = question.filter(|_| resolution.status == QuestionStatus::Answered);
        let text = question.map(|question| answer_text(&question, resolution));
        match text.filter(|text| !text.is_empty()) {
            Some(text) => self.human(session_id, &text),
            None => Vec::new(),
        }
    }

    /// The agent stopped: what it did since the last words is what they led to.
    pub fn finish(&mut self) -> Vec<TwinEpisode> {
        if self.open.is_empty() {
            return Vec::new();
        }
        let mut after = self.work();
        if self.spoke {
            if !after.is_empty() {
                after.push('\n');
            }
            after.push_str("Reply: ");
            after.push_str(utf16::head(&self.reply, REPLY_LIMIT));
        }
        let after = present(utf16::head(&after, FIELD_LIMIT));
        let mut closed = std::mem::take(&mut self.open);
        for episode in &mut closed {
            episode.after.clone_from(&after);
        }
        closed
    }

    pub fn last_step(&self) -> Option<&str> {
        self.steps.back().map(String::as_str)
    }
}
