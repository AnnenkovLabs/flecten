//! The mode of the work, told to the model once and remembered by the history.

use std::borrow::Cow;

use fl_base::prompt;
use fl_base::strings::fill;
use fl_proto::difficulty::Difficulty;

use crate::event::RunRole;
use crate::message::Message;

/// The mode of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveredDifficulty {
    pub difficulty: Difficulty,
    /// Text the model has not seen yet; absent when the history already carries the mode.
    pub note: Option<String>,
}

/// What the mode asks for; nothing for the usual way of working.
fn instructions(difficulty: Difficulty) -> Option<Cow<'static, str>> {
    Some(match difficulty {
        Difficulty::Standard => return None,
        Difficulty::Cardinal => prompt!("difficulty/cardinal.md", trim),
        Difficulty::Flash => prompt!("difficulty/flash.md", trim),
        Difficulty::UxOverthink => prompt!("difficulty/ux-overthink.md", trim),
        Difficulty::CrashTest => prompt!("difficulty/crash-test.md", trim),
        Difficulty::Persistent => prompt!("difficulty/persistent.md", trim),
    })
}

fn note_for(difficulty: Difficulty, role: Option<RunRole>) -> String {
    match instructions(difficulty) {
        None => prompt!("difficulty/standard.md", trim).into_owned(),
        Some(_) if role == Some(RunRole::Talker) => fill(
            &prompt!("difficulty/talker.md", trim),
            &[("mode", difficulty.name())],
        )
        .into_owned(),
        Some(text) => format!("{text}\n\n{}", prompt!("difficulty/frame.md", trim)),
    }
}

/// What Twin should expect from the mode; nothing for the usual way of working.
pub fn difficulty_for_twin(difficulty: Difficulty) -> Option<String> {
    let instructions = instructions(difficulty)?;
    let values = [("mode", difficulty.name()), ("instructions", &instructions)];
    Some(fill(&prompt!("difficulty/twin.md", trim), &values).into_owned())
}

/// The history itself remembers the mode, so restarts and branch switches need no extra state.
fn active_difficulty(history: &[Message]) -> Option<Difficulty> {
    history
        .iter()
        .rev()
        .find_map(|message| message.as_user()?.difficulty)
}

/// The mode of the next run. A run that names none keeps the one already in force.
pub fn deliver_difficulty(
    requested: Option<Difficulty>,
    history: &[Message],
    role: Option<RunRole>,
) -> Option<DeliveredDifficulty> {
    let active = active_difficulty(history);
    let difficulty = requested.or(active)?;
    if difficulty == active.unwrap_or_default() {
        return active.map(|difficulty| DeliveredDifficulty {
            difficulty,
            note: None,
        });
    }
    Some(DeliveredDifficulty {
        difficulty,
        note: Some(note_for(difficulty, role)),
    })
}

/// The mode in force with its whole text, for a compaction, which drops the delivered one. A
/// switched-off mode is restated too: the kept request may quote it.
pub fn restate_difficulty(
    history: &[Message],
    role: Option<RunRole>,
) -> Option<(Difficulty, String)> {
    let difficulty = active_difficulty(history)?;
    Some((difficulty, note_for(difficulty, role)))
}
