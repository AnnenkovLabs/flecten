//! The character of the work. How much the model thinks stays with the reasoning level.

use serde::Deserialize;
use serde_json::Value;

use crate::str_enum;

str_enum!(
    #[derive(Default)]
    Difficulty {
        #[default]
        Standard = "standard", Cardinal = "cardinal", Flash = "flash", UxOverthink = "ux-overthink",
        CrashTest = "crash-test", Persistent = "persistent",
    }
);

impl Difficulty {
    /// Product name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Standard => "Standard",
            Difficulty::Cardinal => "Cardinal",
            Difficulty::Flash => "Flash",
            Difficulty::UxOverthink => "UX Overthink",
            Difficulty::CrashTest => "Crash Test",
            Difficulty::Persistent => "Persistent",
        }
    }
}

/// The chat's current mode from its journal. A resumed Worker can start without a new parent run.
pub fn last_difficulty(events: &[Value]) -> Difficulty {
    events
        .iter()
        .rev()
        .find_map(|event| {
            let source = if event["type"] == "worker.event" {
                &event["event"]
            } else {
                event
            };
            if source["type"] != "session.started" {
                return None;
            }
            Difficulty::deserialize(&source["difficulty"]).ok()
        })
        .unwrap_or_default()
}
