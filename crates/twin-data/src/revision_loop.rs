//! Notices that asking for one more revision will not change anything.

use std::collections::{HashMap, HashSet};

use fl_base::strings::trim;
use fl_proto_services::twin::TwinPhase;
use fl_text::{RepetitionChannel, describe_repetition, detect_repetition};

/// A revision Twin is about to ask for, and the work it is about.
#[derive(Debug, Clone, Copy)]
pub struct RevisionCheck<'a> {
    pub phase: TwinPhase,
    pub voice: &'a str,
    pub instructions: &'a str,
    /// The final reply.
    pub result: Option<&'a str>,
    /// The last recorded step of the work.
    pub last_step: Option<&'a str>,
}

/// Stops revisions that go in circles, however many there were: a text that repeats itself, the
/// same request twice in one phase, or final work that a revision left as it was.
#[derive(Debug, Default)]
pub struct TwinRevisionLoopGuard {
    requests: HashMap<TwinPhase, HashSet<String>>,
    final_work: HashSet<String>,
}

/// The words alone, so that case and punctuation do not make a text look new.
fn words(text: &str) -> String {
    let words: Vec<String> = text
        .split(|char: char| !char.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    words.join(" ")
}

impl TwinRevisionLoopGuard {
    /// Forgets everything, as when the user writes something new.
    pub fn reset(&mut self) {
        self.requests.clear();
        self.final_work.clear();
    }

    /// Takes a revision; answers why it must not be sent when it would go in circles.
    pub fn observe(&mut self, revision: &RevisionCheck<'_>) -> Option<String> {
        let repeated = [revision.voice, revision.instructions]
            .into_iter()
            .find_map(detect_repetition);
        if let Some(found) = repeated {
            return Some(describe_repetition(&found, RepetitionChannel::Output));
        }
        let request = match trim(revision.instructions) {
            "" => revision.voice,
            instructions => instructions,
        };
        let request = words(request);
        let seen = self.requests.entry(revision.phase).or_default();
        if !request.is_empty() && !seen.insert(request) {
            return Some("Twin repeated the same revision request. Stopped automatic revisions to prevent a loop.".into());
        }
        if revision.phase != TwinPhase::Final {
            return None;
        }
        let result = revision.result.unwrap_or_default();
        let work = words(&format!(
            "{result}\n{}",
            revision.last_step.unwrap_or_default()
        ));
        (!work.is_empty() && !self.final_work.insert(work)).then(|| {
            "Agent output did not change after the previous revision. Stopped automatic revisions to prevent a loop.".into()
        })
    }
}
