//! Learns from the words of the user, one batch of messages at a time.

use fl_base::markdown::markdown_data;
use fl_base::{Abort, BoxFuture, Error, Result, utf16};
use fl_proto_services::twin::{
    TwinArea, TwinCandidate, TwinLayer, TwinTraceKind, TwinTraceStatus, TwinUsage,
};
use fl_twin_data::{SourceMessage, TwinAdditions, area_index};
use serde::Serialize;

use crate::extraction::{Accepted, accept_extraction, extraction_format};
use crate::infer::Inference;
use crate::target::{TwinTarget, inner};
use crate::toolkit::Toolkit;
use crate::trace::{Trace, step};
use crate::usage::{nothing_spent, together};

/// Characters and messages of one request.
const BATCH_CHARS: usize = 80_000;
const BATCH_MESSAGES: usize = 120;
/// Entries of the library a request shows.
const KNOWN_ENTRIES: usize = 240;

/// Saves what one of several batches taught, before the next is read.
pub(crate) type Commit =
    Box<dyn Fn(TwinAdditions, TwinUsage) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Everything about a lesson but the messages.
pub(crate) struct Lesson<'a> {
    pub target: &'a TwinTarget,
    /// What the library already knows.
    pub known: Vec<TwinCandidate>,
    pub secrets: &'a [String],
    pub toolkit: Option<&'a Toolkit>,
    pub trace: &'a Trace,
    pub signal: &'a Abort,
}

/// What a lesson taught.
#[derive(Debug)]
pub(crate) struct Learned {
    /// Only of a single batch: several are committed one by one.
    pub additions: TwinAdditions,
    pub usage: TwinUsage,
    /// Batches that failed; their messages stay unread.
    pub unread: usize,
}

fn size(message: &SourceMessage) -> usize {
    let work = [
        &message.preceding_assistant,
        &message.before,
        &message.after,
    ];
    let work = work.into_iter().flatten().map(|text| utf16::len(text));
    utf16::len(&message.text) + work.sum::<usize>()
}

fn batches(messages: Vec<SourceMessage>) -> Vec<Vec<SourceMessage>> {
    let mut batches: Vec<Vec<SourceMessage>> = Vec::new();
    let mut chars = 0;
    for message in messages {
        let size = size(&message);
        match batches.last_mut() {
            Some(batch) if batch.len() < BATCH_MESSAGES && chars + size <= BATCH_CHARS => {
                batch.push(message);
                chars += size;
            }
            _ => {
                batches.push(vec![message]);
                chars = size;
            }
        }
    }
    batches
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown<'a> {
    id: &'a str,
    layer: TwinLayer,
    #[serde(flatten)]
    area: Option<&'a TwinArea>,
    summary: &'a str,
    applies_when: &'a str,
}

/// What fits of the library. Conclusions come before cases however old they are, or the model
/// words the same one again; the newest of each kind win the room.
fn shown_entries(known: &[TwinCandidate]) -> Vec<&TwinCandidate> {
    let is_case = |entry: &TwinCandidate| entry.layer == TwinLayer::Case;
    let conclusions = known.iter().filter(|entry| !is_case(entry)).count();
    let mut old_conclusions = conclusions.saturating_sub(KNOWN_ENTRIES);
    let room = KNOWN_ENTRIES.saturating_sub(conclusions);
    let mut old_cases = (known.len() - conclusions).saturating_sub(room);
    let is_shown = |entry: &&TwinCandidate| {
        let skip = if is_case(entry) {
            &mut old_cases
        } else {
            &mut old_conclusions
        };
        let is_old = *skip > 0;
        *skip = skip.saturating_sub(1);
        !is_old
    };
    known.iter().filter(is_shown).collect()
}

fn payload(batch: &[SourceMessage], known: &[TwinCandidate]) -> Result<String> {
    let areas: Vec<&TwinArea> = known
        .iter()
        .filter_map(|entry| entry.area.as_ref())
        .collect();
    let types = Some(area_index(&areas)).filter(|index| !index.is_empty());
    let shown = shown_entries(known);
    let count = format!("{} of {}", shown.len(), known.len());
    let shown: Vec<Shown<'_>> = shown
        .iter()
        .map(|entry| Shown {
            id: &entry.id,
            layer: entry.layer,
            area: entry.area.as_ref(),
            summary: &entry.summary,
            applies_when: &entry.applies_when,
        })
        .collect();
    let mut parts = vec![
        markdown_data("Types in use", &[], types.as_deref().unwrap_or("None yet.")),
        markdown_data(
            "Library entries",
            &[("Shown", Some(count))],
            &serde_json::to_string(&shown)?,
        ),
    ];
    for message in batch {
        let mut add = |title: &str, text: &Option<String>| {
            if let Some(text) = text.as_ref().filter(|text| !text.is_empty()) {
                parts.push(markdown_data(title, &[], text));
            }
        };
        add(
            "What I was told before I wrote",
            &message.preceding_assistant,
        );
        add("What the agent had done", &message.before);
        let fields = [
            ("Source message ID", Some(message.id.clone())),
            ("Reference", Some(message.reference.clone())),
        ];
        let words = markdown_data("My message", &fields, &message.text);
        parts.push(words);
        if let Some(after) = message.after.as_ref().filter(|text| !text.is_empty()) {
            parts.push(markdown_data("What it did after my message", &[], after));
        }
    }
    Ok(parts.join("\n\n"))
}

impl Lesson<'_> {
    /// Reads every batch. A batch that fails is skipped, so its messages can be read again later;
    /// the lesson fails only when nothing could be learned. The error has a `TwinFailure` with the
    /// cost of all requests.
    pub async fn learn(
        mut self,
        messages: Vec<SourceMessage>,
        commit: Option<Commit>,
    ) -> Result<Learned> {
        let batches = batches(messages);
        let trace = self.trace;
        let total = batches.len();
        let mut learned = Learned {
            additions: TwinAdditions::default(),
            usage: nothing_spent(),
            unread: 0,
        };
        let mut is_learned = total == 0;
        let mut failed = None;
        for (index, batch) in batches.into_iter().enumerate() {
            if let Err(reason) = self.signal.check() {
                return Err(self.failure(reason, learned.usage));
            }
            let show = |detail: String, status| {
                if total > 1 {
                    let label = format!("Batch {} / {total}", index + 1);
                    let id = format!("batch-{index}");
                    trace(step(
                        TwinTraceKind::Batch,
                        &id,
                        &label,
                        Some(detail),
                        status,
                    ));
                }
            };
            show(format!("{} items", batch.len()), TwinTraceStatus::Running);
            let accepted = match self.read(&batch, total == 1, &mut learned.usage).await {
                Ok(accepted) => accepted,
                Err(error) => {
                    // A stopped request can fail in many ways; the reason is what the user did.
                    if let Some(reason) = self.signal.reason() {
                        return Err(self.failure(reason, learned.usage));
                    }
                    let detail = utf16::head(&error.message, 140).to_owned();
                    show(detail, TwinTraceStatus::Error);
                    failed = Some(error);
                    learned.unread += 1;
                    continue;
                }
            };
            is_learned = true;
            let detail = format!("{} items · +{}", batch.len(), accepted.candidates.len());
            let additions = self.note(&batch, accepted);
            match commit.as_ref().filter(|_| total > 1) {
                Some(commit) => {
                    let saved = commit(additions, learned.usage.clone()).await;
                    saved.map_err(|error| self.failure(error, learned.usage.clone()))?;
                }
                None => learned.additions = additions,
            }
            show(detail, TwinTraceStatus::Done);
        }
        match failed.filter(|_| !is_learned) {
            Some(error) => Err(self.failure(error, learned.usage)),
            None => Ok(learned),
        }
    }

    fn failure(&self, error: Error, usage: TwinUsage) -> Error {
        self.target.failure(error, usage, false)
    }

    async fn read(
        &self,
        batch: &[SourceMessage],
        is_only: bool,
        usage: &mut TwinUsage,
    ) -> Result<Accepted> {
        let inference = Inference {
            target: self.target,
            system: &fl_base::prompt!("twin-learn.md"),
            format: extraction_format(),
            toolkit: self.toolkit,
            trace: self.trace,
            signal: self.signal,
        };
        let answer = inference.ask(payload(batch, &self.known)?).await;
        let spent = match &answer {
            Ok((_, spent)) => spent.clone(),
            Err(error) => inner(error).map_or_else(nothing_spent, |failure| failure.usage.clone()),
        };
        *usage = together(std::mem::take(usage), spent);
        accept_extraction(answer?.0, batch, &self.known, self.secrets, is_only)
    }

    /// Makes what a batch taught known to the next ones.
    fn note(&mut self, batch: &[SourceMessage], accepted: Accepted) -> TwinAdditions {
        for candidate in &accepted.candidates {
            if !self.known.iter().any(|entry| entry.id == candidate.id) {
                self.known.push(candidate.clone());
            }
        }
        TwinAdditions {
            candidates: accepted.candidates,
            digests: batch.iter().map(|message| message.digest.clone()).collect(),
            retired: accepted.retired,
        }
    }
}
