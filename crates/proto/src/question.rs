//! Questions the agent asks and the answers it reads.

use serde::{Deserialize, Serialize};

use crate::check::{count, join, js_trim, len, opt_len, opt_trimmed, strings, trimmed};
use crate::plan::{PlanAnswer, PlanDocument};
use crate::{Issue, Validate, parsed, str_enum};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionOption {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

str_enum!(QuestionKind { Plan = "plan" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QuestionItem {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<QuestionOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multiple: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_custom: Option<bool>,
    /// A plan waiting for approval: the interface shows its own two choices.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<QuestionKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<PlanDocument>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PendingQuestion {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    pub questions: Vec<QuestionItem>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QuestionAnswer {
    pub id: String,
    pub values: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<PlanAnswer>,
}

str_enum!(QuestionStatus { Answered = "answered", Dismissed = "dismissed", Aborted = "aborted" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionResolution {
    pub id: String,
    pub status: QuestionStatus,
    pub answers: Vec<QuestionAnswer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What a tool hands to the question gate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionPrompt {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    pub questions: Vec<QuestionItem>,
}

/// `question.requested` and `question.resolved`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum QuestionEvent {
    #[serde(rename = "question.requested", rename_all = "camelCase")]
    Requested {
        session_id: String,
        question: PendingQuestion,
    },
    #[serde(rename = "question.resolved", rename_all = "camelCase")]
    Resolved {
        session_id: String,
        resolution: QuestionResolution,
    },
}

/// `question.respond` and `question.dismiss`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum QuestionCommand {
    #[serde(rename = "question.respond", rename_all = "camelCase")]
    Respond {
        request_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        id: String,
        answers: Vec<QuestionAnswer>,
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    #[serde(rename = "question.dismiss", rename_all = "camelCase")]
    Dismiss {
        request_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
}

const RECOMMENDED_SUFFIX: &str = " (recommended)";

/// Splits "Name (recommended)" into the name and the mark.
pub fn parse_recommended_label(label: &str) -> (&str, bool) {
    let at = label
        .len()
        .checked_sub(RECOMMENDED_SUFFIX.len())
        .filter(|&at| at > 0);
    match at.and_then(|at| Some((label.get(..at)?, label.get(at..)?))) {
        Some((text, suffix)) if suffix.eq_ignore_ascii_case(RECOMMENDED_SUFFIX) => {
            (js_trim(text), true)
        }
        _ => (label, false),
    }
}

fn format_answer(answer: Option<&QuestionAnswer>) -> String {
    let Some(answer) = answer else {
        return "(no answer)".to_owned();
    };
    let mut parts: Vec<&str> = answer
        .values
        .iter()
        .map(|value| js_trim(parse_recommended_label(value).0))
        .filter(|value| !value.is_empty())
        .collect();
    let custom = answer.custom_text.as_deref().map_or("", js_trim);
    if !custom.is_empty() && !parts.contains(&custom) {
        parts.push(custom);
    }
    if parts.is_empty() {
        "(no answer)".to_owned()
    } else {
        parts.join(", ")
    }
}

/// The tool result for answered questions; the heading is usually "User answered:".
pub fn format_question_answers(
    questions: &[QuestionItem],
    answers: &[QuestionAnswer],
    note: Option<&str>,
    heading: &str,
) -> String {
    let mut lines = vec![heading.to_owned()];
    for item in questions {
        let answer = answers.iter().rev().find(|answer| answer.id == item.id);
        lines.push(format!(
            "- {} ({}): {}",
            item.header,
            item.question,
            format_answer(answer)
        ));
    }
    if let Some(note) = note.map(js_trim).filter(|note| !note.is_empty()) {
        lines.push(format!("Note: {note}"));
    }
    lines.join("\n")
}

/// What the model reads when a background question is dismissed.
pub fn format_question_dismissal(questions: &[QuestionItem], note: Option<&str>) -> String {
    let headers: Vec<&str> = questions.iter().map(|item| item.header.as_str()).collect();
    let headers = headers.join(", ");
    let base = if headers.is_empty() {
        "User dismissed the background question without answering.".to_owned()
    } else {
        format!("User dismissed the background question ({headers}) without answering.")
    };
    match note.map(js_trim).filter(|note| !note.is_empty()) {
        Some(note) => format!("{base} Note: {note}"),
        None => format!("{base} Proceed with sensible defaults."),
    }
}

impl Validate for QuestionOption {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        trimmed(&mut self.label, 1, 160, path, "label")?;
        opt_trimmed(&mut self.description, 0, 400, path, "description")
    }
}

impl Validate for QuestionItem {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        trimmed(&mut self.id, 1, 64, path, "id")?;
        trimmed(&mut self.header, 1, 40, path, "header")?;
        trimmed(&mut self.question, 1, 1000, path, "question")?;
        count(self.options.len(), 0, 10, path, "options")?;
        self.options.validate(&join(path, "options"))
    }
}

impl Validate for PendingQuestion {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        count(self.questions.len(), 1, 6, path, "questions")?;
        self.questions.validate(&join(path, "questions"))
    }
}

impl Validate for QuestionAnswer {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        trimmed(&mut self.id, 1, 64, path, "id")?;
        strings(&self.values, 20, 0, 4000, path, "values")?;
        opt_len(&self.custom_text, 0, 4000, path, "customText")?;
        self.plan.validate(&join(path, "plan"))
    }
}

impl Validate for QuestionResolution {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        self.answers.validate(&join(path, "answers"))?;
        opt_len(&self.note, 0, 4000, path, "note")
    }
}

parsed!(
    QuestionOption,
    QuestionItem,
    PendingQuestion,
    QuestionAnswer,
    QuestionResolution
);
