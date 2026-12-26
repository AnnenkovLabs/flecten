//! What a task or a line asks the person, and how they answer.

use fl_atlas::lines::TaskDecision;
use fl_proto::question::{PendingQuestion, QuestionAnswer};
use fl_proto::session_state::SessionApproval;
use fl_proto_services::lines::LinesRisk;
use serde::{Deserialize, Serialize};

/// A tool call that waits for permission.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub id: String,
    pub tool: String,
    pub target: String,
    pub reason: String,
    /// The kind of permission.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// The permission engine requires the person's own answer, whatever any rule says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub human_only: Option<bool>,
    /// Destructive operations of the call, by the ids of the destructive rules.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risks: Option<Vec<LinesRisk>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    /// A plain sentence on what the command does, once the small model has written one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
}

impl From<&SessionApproval> for Approval {
    fn from(approval: &SessionApproval) -> Self {
        let risks = approval.risks.as_ref().map(|risks| {
            risks
                .iter()
                .map(|risk| LinesRisk {
                    id: risk.id.clone(),
                    label: Some(risk.label.clone()),
                })
                .collect()
        });
        Self {
            id: approval.id.clone(),
            tool: approval.tool.clone(),
            target: approval.target.clone(),
            reason: approval.reason.clone(),
            action: Some(approval.action.clone()),
            human_only: approval.human_only,
            risks,
            cwd: approval.cwd.clone(),
            call_id: approval.call_id.clone(),
            explanation: None,
            created_at: Some(approval.created_at),
        }
    }
}

/// Something that waits for the person.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Pending {
    Approval { approval: Approval },
    Question { question: PendingQuestion },
}

/// How a thread that waits on the person ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadAnswer {
    Done,
    Cancelled,
}

/// The person's answer to an item of the inbox.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Response {
    Approval {
        approval: TaskDecision,
        feedback: Option<String>,
    },
    Answers {
        answers: Vec<QuestionAnswer>,
    },
    Thread {
        thread: ThreadAnswer,
        reason: String,
    },
}
