//! The events that tell a line what one of its chats does and asks.

use fl_app::daemon::Approval;
use fl_base::json::JsonObject;
use fl_base::utf16;
use fl_proto::question::PendingQuestion;
use serde_json::{Value, json};

use super::Observed;
use super::session::{Session, text};

const REASON: usize = 400;

/// The task event of one chat; only chats that work for a line have one.
pub(super) struct Task<'a> {
    pub workspace: &'a Observed,
    pub id: &'a str,
    pub owned: bool,
}

impl Task<'_> {
    pub fn event(
        &self,
        state: Option<&str>,
        body: &str,
        key: &str,
        mut fields: Value,
    ) -> Option<Value> {
        if !self.owned {
            return None;
        }
        fields["kind"] = "task".into();
        fields["project"] = self.workspace.cwd().into();
        fields["sessionId"] = self.id.into();
        fields["body"] = body.into();
        fields["source"] = self.workspace.cwd().into();
        fields["trust"] = "relay".into();
        if let Some(state) = state {
            fields["state"] = state.into();
            fields["reason"] = state.into();
        }
        let state = state.unwrap_or("undefined");
        fields["dedupeKey"] = format!("{}/{}/{state}/{key}", self.workspace.id(), self.id).into();
        Some(fields)
    }

    pub fn approval(&self, session: &mut Session, event: &JsonObject) -> Option<Value> {
        let approval = event.get("approval").cloned().unwrap_or_default();
        let mut approval = fl_base::json::from_value::<Approval>(approval).ok()?;
        let explained = approval
            .call_id
            .as_ref()
            .and_then(|call| session.explained.get(call));
        if let Some(explanation) = explained {
            approval.explanation = Some(explanation.clone());
        }
        session.pending.insert(approval.id.clone());
        let body = format!(
            "{} {} {} ({})",
            approval.tool,
            approval.target,
            utf16::head(&approval.reason, REASON),
            approval.id
        );
        let fields = json!({ "pending": { "approval": approval } });
        self.event(Some("waiting_approval"), &body, &approval.id, fields)
    }

    pub fn explained(&self, session: &mut Session, event: &JsonObject) -> Option<Value> {
        let (call, sentence) = (text(event, "callId")?, text(event, "explanation")?);
        session
            .explained
            .insert(call.to_owned(), sentence.to_owned());
        if session.pending.is_empty() {
            return None;
        }
        let fields = json!({ "explained": { "callId": call, "text": sentence } });
        self.event(None, "", call, fields)
    }

    pub fn question(&self, session: &mut Session, event: &JsonObject) -> Option<Value> {
        let question = event.get("question").cloned().unwrap_or_default();
        let question = fl_base::json::from_value::<PendingQuestion>(question).ok()?;
        session.pending.insert(question.id.clone());
        let body: Vec<String> = question
            .questions
            .iter()
            .map(|item| {
                let options: Vec<&str> = item.options.iter().map(|o| o.label.as_str()).collect();
                format!("{} {} ({})", item.question, options.join(", "), question.id)
            })
            .collect();
        let fields = json!({ "pending": { "question": question } });
        self.event(
            Some("waiting_answer"),
            &body.join("\n"),
            &question.id,
            fields,
        )
    }
}
