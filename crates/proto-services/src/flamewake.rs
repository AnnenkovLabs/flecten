//! Contract of Flamewake: the voice agent of the desktop runs as a child of the daemon and
//! speaks JSON lines. `Tell` goes from the engine to the page, `Ask` the other way.

mod ask;
mod tell;

pub use ask::*;
pub use tell::*;

use fl_proto::check::{ensure, len, number};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A model of a provider that is set up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeModel {
    pub provider: String,
    pub model: String,
}

str_enum!(FlamewakeLang { Ru = "ru", Uk = "uk", En = "en" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeSettings {
    /// True when a Fireworks key is set. The key itself never leaves the daemon.
    pub key: bool,
    /// What it thinks with. Null: its own model at Fireworks.
    #[serde(deserialize_with = "Option::deserialize")]
    pub model: Option<FlamewakeModel>,
    pub lang: FlamewakeLang,
    #[serde(serialize_with = "number")]
    pub usd_per_hour: f64,
    /// Programs whose windows the model never sees.
    pub private: Vec<String>,
    /// Names and words the person often says.
    pub terms: Vec<String>,
    pub talk_key: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub mic: Option<String>,
    pub calm: bool,
    /// The first evening is over.
    pub met: bool,
}

str_enum!(
    /// The settings `set` can name.
    FlamewakeSettingName {
        Key = "key", Model = "model", Lang = "lang", UsdPerHour = "usd_per_hour",
        Private = "private", Terms = "terms", TalkKey = "talk_key", Mic = "mic",
        Calm = "calm", Met = "met",
    }
);

str_enum!(
    /// The parts of the system the engine needs.
    FlamewakeNeed {
        Key = "key", Ears = "ears", Plugin = "plugin", Accessibility = "accessibility",
        Screen = "screen", Microphone = "microphone",
    }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeImageUrl {
    /// A data URL.
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum FlamewakePart {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image_url")]
    ImageUrl { image_url: FlamewakeImageUrl },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FlamewakeContent {
    Text(String),
    Parts(Vec<FlamewakePart>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeFunctionCall {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeToolCall {
    pub id: String,
    pub function: FlamewakeFunctionCall,
}

/// A message in the chat completions format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum FlamewakeMessage {
    System {
        content: String,
    },
    User {
        content: FlamewakeContent,
    },
    Assistant {
        content: String,
        tool_calls: Vec<FlamewakeToolCall>,
    },
    Tool {
        tool_call_id: String,
        content: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeFunction {
    pub name: String,
    pub description: String,
    pub parameters: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeTool {
    pub function: FlamewakeFunction,
}

str_enum!(FlamewakeRunStatus {
    Missing = "missing", Off = "off", Starting = "starting", On = "on", Failed = "failed",
});

/// What the daemon knows about the engine, sent as `flamewake.changed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeStatus {
    /// `missing`: no engine here, so the window hides Flamewake.
    pub status: FlamewakeRunStatus,
    /// One plain sentence for `failed`.
    #[serde(deserialize_with = "Option::deserialize")]
    pub error: Option<String>,
}

pub(crate) fn model_ok(model: &FlamewakeModel, path: &str) -> Result<(), Issue> {
    len(&model.provider, 1, usize::MAX, path, "provider")?;
    len(&model.model, 1, usize::MAX, path, "model")
}

impl Validate for FlamewakeModel {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        model_ok(self, path)
    }
}

impl Validate for FlamewakeSettings {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.model.validate(&fl_proto::check::join(path, "model"))?;
        ensure(
            self.usd_per_hour > 0.0,
            path,
            "usd_per_hour",
            "Expected a positive number",
        )?;
        len(&self.talk_key, 1, usize::MAX, path, "talk_key")
    }
}

impl Validate for FlamewakeStatus {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

parsed!(FlamewakeModel, FlamewakeSettings, FlamewakeStatus);
