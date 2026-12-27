//! What the engine tells the page and the daemon.

use fl_proto::check::{ensure, join, number};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use super::{
    FlamewakeMessage, FlamewakeModel, FlamewakeNeed, FlamewakeSettings, FlamewakeTool, model_ok,
};

str_enum!(FlamewakeSystem { Linux = "linux", Macos = "macos", Windows = "windows" });
str_enum!(FlamewakeState {
    Off = "off", Listening = "listening", Thinking = "thinking", Working = "working",
    Waiting = "waiting", Needs = "needs",
});
str_enum!(FlamewakeSaidKind { Task = "task", Dictation = "dictation", Typed = "typed", Line = "line" });
str_enum!(FlamewakeActState { Now = "now", Done = "done", Failed = "failed", Cancelled = "cancelled" });
str_enum!(FlamewakeCheck {
    Key = "key", Ears = "ears", Plugin = "plugin", Accessibility = "accessibility",
    Screen = "screen", Microphone = "microphone", Study = "study",
});
str_enum!(FlamewakeEffort { None = "none", Low = "low", High = "high" });

/// A model of the product that can see pictures and use tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlamewakeListedModel {
    pub provider: String,
    pub model: String,
    /// Names for the person.
    pub provider_name: String,
    pub name: String,
    /// False: the hourly limit cannot count it.
    pub priced: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum FlamewakeTell {
    Hello {
        system: FlamewakeSystem,
        version: String,
        settings: FlamewakeSettings,
        mics: Vec<String>,
        /// What matters on this system, in the order to set up.
        needs: Vec<FlamewakeNeed>,
    },
    State {
        state: FlamewakeState,
        #[serde(default)]
        text: String,
    },
    /// Loudness of the voice 0..1. Never stored.
    Level {
        #[serde(serialize_with = "number")]
        value: f64,
    },
    /// Words while the person speaks. Never stored.
    Heard {
        firm: String,
        loose: String,
        done: bool,
    },
    /// Speech recognition cannot keep up, the microphone was closed. Never stored.
    Behind,
    Said {
        #[serde(serialize_with = "number")]
        id: f64,
        text: String,
        kind: FlamewakeSaidKind,
        #[serde(serialize_with = "number")]
        at: f64,
        /// Name of the line that asked, for `kind: "line"`.
        #[serde(skip_serializing_if = "Option::is_none")]
        from: Option<String>,
    },
    Act {
        #[serde(serialize_with = "number")]
        said: f64,
        id: String,
        text: String,
        state: FlamewakeActState,
        why: String,
    },
    Answer {
        #[serde(serialize_with = "number")]
        said: f64,
        text: String,
    },
    /// The countdown before something that cannot be undone. `left` 0 means it is over.
    Fuse {
        text: String,
        #[serde(serialize_with = "number")]
        left: f64,
        #[serde(serialize_with = "number")]
        total: f64,
    },
    Notes {
        items: Vec<String>,
    },
    Spent {
        #[serde(serialize_with = "number")]
        hour: f64,
        #[serde(serialize_with = "number")]
        limit: f64,
    },
    Check {
        what: FlamewakeCheck,
        ok: bool,
        text: String,
        #[serde(serialize_with = "number")]
        progress: f64,
    },
    Study {
        text: String,
    },
    /// From the daemon, not the engine.
    Models {
        items: Vec<FlamewakeListedModel>,
    },
    /// The person asked for the page, or it has to be seen.
    Show,
    /// For the daemon only: hand work to another part of the product.
    Pass {
        id: String,
        to: String,
        text: String,
    },
    /// For the daemon only: ask a model. Chat completions format.
    Think {
        id: String,
        provider: String,
        model: String,
        messages: Vec<FlamewakeMessage>,
        tools: Vec<FlamewakeTool>,
        effort: FlamewakeEffort,
        max_tokens: u64,
    },
    /// For the daemon only: the answer to `think` is not needed any more.
    Unthink {
        id: String,
    },
    /// For the daemon only: a task from a line is over.
    Finished {
        task: String,
        ok: bool,
        text: String,
    },
}

impl Validate for FlamewakeTell {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            FlamewakeTell::Hello { settings, .. } => settings.validate(&join(path, "settings")),
            FlamewakeTell::Models { items } => items.iter().try_for_each(|item| {
                let model = FlamewakeModel {
                    provider: item.provider.clone(),
                    model: item.model.clone(),
                };
                model_ok(&model, &join(path, "items"))
            }),
            FlamewakeTell::Think { max_tokens, .. } => ensure(
                *max_tokens > 0,
                path,
                "max_tokens",
                "Expected a positive number",
            ),
            _ => Ok(()),
        }
    }
}

parsed!(FlamewakeTell);
