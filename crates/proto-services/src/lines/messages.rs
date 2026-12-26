//! What travels with messages: context, snooze, origin, feedback and the tool arguments.

use fl_proto::check::{ensure, len, opt_len, some};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

str_enum!(LinesContextKind { Selection = "selection", Chat = "chat", Page = "page", Diff = "diff" });
str_enum!(LinesFeedback { Like = "like", Dislike = "dislike" });
str_enum!(
    /// `browser` is the remote client on a large screen.
    LinesDevice { Desktop = "desktop", Browser = "browser", Phone = "phone", Plugin = "plugin" }
);
str_enum!(LinesInput { Text = "text", Voice = "voice" });
str_enum!(LinesHeld {
    Away = "away", QuietHours = "quiet_hours", InitiativeOff = "initiative_off", Paused = "paused",
});

/// What the person sends to a line from a mention or a context menu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesContext {
    pub kind: LinesContextKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub text: String,
}

/// When a snoozed message comes back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LinesSnoozeUntil {
    At {
        at: String,
    },
    /// When the person is back.
    Back {
        back: bool,
    },
    /// When they are at the desktop.
    Desk {
        desk: bool,
    },
}

/// Stored next to every person message in a line's session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesMessageOrigin {
    pub device: LinesDevice,
    pub input: LinesInput,
    /// Share of the characters that came from voice input, 0 to 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_share: Option<u8>,
    /// Plugin channel id when `device` is `plugin`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The plugin's own id of the message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub react_to: Option<String>,
}

/// Arguments of the `say` tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesSayArgs {
    pub text: String,
    /// Thread ids this message delivers on; their wakes are cleared.
    #[serde(default)]
    pub threads: Vec<String>,
    #[serde(default)]
    pub done: bool,
}

/// Arguments of the `react` tool call. An empty `emoji` takes the reaction back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesReactArgs {
    pub emoji: String,
    /// The id from the message's `Message id` line; left out for the newest one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub done: bool,
}

/// The journal outlives the reasons, so one that no longer exists reads as none.
fn held<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<LinesHeld>, D::Error> {
    Ok(LinesHeld::deserialize(Value::deserialize(deserializer)?).ok())
}

/// What the runtime adds to a `say` tool result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesSayResult {
    pub delivered: bool,
    /// True when the turn was not started by the person.
    pub proactive: bool,
    /// Set when the message was held for the digest.
    #[serde(
        default,
        deserialize_with = "held",
        skip_serializing_if = "Option::is_none"
    )]
    pub held: Option<LinesHeld>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub feedback: Option<LinesFeedback>,
}

impl Validate for LinesContext {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.title, 0, 200, path, "title")?;
        len(&self.text, 0, 20_000, path, "text")
    }
}

impl Validate for LinesSnoozeUntil {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let ok = !matches!(
            self,
            Self::Back { back: false } | Self::Desk { desk: false }
        );
        ensure(ok, path, "", "Expected true")
    }
}

impl Validate for LinesMessageOrigin {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.voice_share.is_none_or(|share| share <= 100),
            path,
            "voiceShare",
            "Expected 0 to 100",
        )?;
        opt_len(&self.react_to, 0, 200, path, "reactTo")
    }
}

impl Validate for LinesSayArgs {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.text, 1, 8000, path, "text")
    }
}

impl Validate for LinesReactArgs {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let ok = self.emoji.is_empty() || emojis::get(&self.emoji).is_some();
        ensure(ok, path, "emoji", "Send exactly one emoji.")
    }
}

impl Validate for LinesSayResult {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

parsed!(
    LinesContext,
    LinesSnoozeUntil,
    LinesMessageOrigin,
    LinesSayArgs,
    LinesReactArgs,
    LinesSayResult
);
