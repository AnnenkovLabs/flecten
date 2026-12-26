//! The checklist of a chat.

use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

str_enum!(
    #[derive(Default)]
    TodoStatus {
        #[default] Pending = "pending", InProgress = "in_progress", Completed = "completed",
        Cancelled = "cancelled",
    }
);

/// One step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TodoItem {
    /// Short imperative description.
    pub content: String,
    #[serde(default)]
    pub status: TodoStatus,
}
