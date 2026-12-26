//! What the page and the daemon ask of the engine.

use fl_proto::check::len;
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{FlamewakeNeed, FlamewakeSettingName};

str_enum!(FlamewakeCheckTarget {
    Key = "key", Ears = "ears", Plugin = "plugin", Accessibility = "accessibility",
    Screen = "screen", Microphone = "microphone", All = "all",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum FlamewakeAsk {
    /// Asks for hello, notes, the past talk, spent and state again.
    Ready,
    Say {
        text: String,
    },
    Talk {
        on: bool,
    },
    Stop,
    Clear,
    /// Empty `new` forgets the note, empty `old` adds one.
    Note {
        old: String,
        new: String,
    },
    Set {
        name: FlamewakeSettingName,
        #[serde(default)]
        value: Value,
    },
    Check {
        what: FlamewakeCheckTarget,
    },
    Fix {
        what: FlamewakeNeed,
    },
    Study,
    /// The page is in front of the person: answers are not drawn on the desktop.
    Home {
        on: bool,
    },
}

/// A piece of a tool call. Calls count from 0 without gaps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlamewakeThoughtCall {
    pub index: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub args: String,
}

/// What only the daemon sends to the engine, next to every `FlamewakeAsk`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FlamewakeDaemonAsk {
    /// Whom `pass` can reach, by name.
    Flecten {
        lines: Vec<String>,
        projects: Vec<String>,
    },
    /// The answer to `pass`: accepted, or why not.
    Passed {
        id: String,
        ok: bool,
        text: String,
    },
    /// Later news about passed work. It starts a turn.
    Told {
        from: String,
        text: String,
    },
    /// A line asks for work on the desktop.
    Task {
        id: String,
        from: String,
        text: String,
    },
    Drop {
        id: String,
    },
    /// A piece of the answer to `think`.
    Thought {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        call: Option<FlamewakeThoughtCall>,
    },
    /// The end of the answer. `refused`: the provider did not accept the sign-in.
    ThoughtEnd {
        id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        error: Option<String>,
        refused: bool,
        #[serde(serialize_with = "fl_proto::check::number")]
        prompt_tokens: f64,
        /// 0 when the price is unknown.
        #[serde(serialize_with = "fl_proto::check::number")]
        usd: f64,
    },
    Quit,
}

impl Validate for FlamewakeAsk {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            FlamewakeAsk::Say { text } => len(text, 1, 8000, path, "text"),
            _ => Ok(()),
        }
    }
}

impl Validate for FlamewakeDaemonAsk {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

parsed!(FlamewakeAsk, FlamewakeDaemonAsk);
