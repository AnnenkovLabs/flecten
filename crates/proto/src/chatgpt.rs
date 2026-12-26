//! Accounts and limits of a ChatGPT sign-in.

use serde::{Deserialize, Serialize};

use crate::check::{ensure, join, len, number, opt_number, range};
use crate::{Issue, Validate, parsed, str_enum};

/// Id of the provider that signing in with ChatGPT adds to the settings.
pub const CHATGPT_PROVIDER_ID: &str = "chatgpt";

/// One usage window of a plan. Its length tells the five-hour one from the weekly one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatGptWindow {
    pub minutes: u64,
    #[serde(serialize_with = "number")]
    pub used_percent: f64,
    /// Unix milliseconds. After it the window is empty again.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
    pub reset_at: Option<f64>,
}

str_enum!(
    /// Which accounts serve first.
    ChatGptPriority { BurnFirst = "burn_first", Normal = "normal", Preserve = "preserve" }
);
str_enum!(ChatGptAccountState { Ready = "ready", Limited = "limited", SignedOut = "signed_out" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatGptAccount {
    pub id: String,
    pub email: String,
    pub plan: String,
    pub priority: ChatGptPriority,
    pub state: ChatGptAccountState,
    /// Shortest window first. Empty until the first answer from ChatGPT.
    pub windows: Vec<ChatGptWindow>,
    /// Unix milliseconds; only for limited accounts.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
    pub limited_until: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum ChatGptLogin {
    Idle,
    Pending { url: String },
    Error { error: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatGptState {
    pub accounts: Vec<ChatGptAccount>,
    /// The account requests go to now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_id: Option<String>,
    pub login: ChatGptLogin,
}

/// Payload of `chatgpt.changed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatGptChanged {
    pub state: ChatGptState,
}

impl Validate for ChatGptWindow {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.minutes > 0,
            path,
            "minutes",
            "Expected a positive number",
        )?;
        range(self.used_percent, 0.0, 100.0, path, "usedPercent")
    }
}

impl Validate for ChatGptAccount {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        self.windows.validate(&join(path, "windows"))
    }
}

impl Validate for ChatGptState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.accounts.validate(&join(path, "accounts"))
    }
}

parsed!(ChatGptWindow, ChatGptAccount, ChatGptState);
