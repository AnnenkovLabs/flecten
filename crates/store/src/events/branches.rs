//! Edited messages make a chat a tree. A branch keeps an immutable beginning of its parent, and
//! every later event belongs to the branch selected last.

use std::collections::{BTreeMap, HashMap};

use fl_base::{Error, Result};
use fl_events::storage::EventEnvelope;
use fl_events::{Event, EventKind};
use fl_proto::message_branches::MessageVersion;

/// The branch of a chat that was never edited.
pub const ORIGINAL_BRANCH: &str = "original";

/// A message of the user in one of its versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchMessage {
    /// The same for all versions of the message.
    pub message_id: String,
    pub variant_id: String,
    pub branch_id: String,
    pub sequence: u64,
}

/// An edit whose new message is not in the journal yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingEdit {
    pub message_id: String,
    pub variant_id: String,
    pub parent_branch_id: String,
}

/// The selected branch of a journal and the versions of its messages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BranchProjection {
    /// Indexes of the events on the selected branch, ascending.
    pub selected: Vec<usize>,
    pub branch_id: String,
    pub message_versions: Vec<MessageVersion>,
    pub visible_messages: Vec<BranchMessage>,
    /// Versions by message id, in the order they were written.
    pub variants: BTreeMap<String, Vec<BranchMessage>>,
    /// The branch to select to see a version, by variant id.
    pub destinations: BTreeMap<String, String>,
    pub pending: Option<PendingEdit>,
}

impl BranchProjection {
    /// The events of the selected branch, out of the ones that were projected.
    pub fn take_selected(&self, envelopes: Vec<EventEnvelope>) -> Vec<EventEnvelope> {
        if self.selected.len() == envelopes.len() {
            return envelopes;
        }
        let mut selected = self.selected.iter().peekable();
        envelopes
            .into_iter()
            .enumerate()
            .filter(|(index, _)| selected.next_if(|next| *next == index).is_some())
            .map(|(_, envelope)| envelope)
            .collect()
    }
}

pub use fl_events::is_user_message;

/// Finds the selected branch in the events of a whole journal.
pub fn project_branches(envelopes: &[EventEnvelope]) -> Result<BranchProjection> {
    let mut projector = Projector::new();
    for envelope in envelopes {
        projector.push(envelope.seq, &Step::of(&envelope.event))?;
    }
    Ok(projector.finish())
}

/// What an event means for the tree.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Step<'a> {
    Edited {
        branch: &'a str,
        parent: &'a str,
        message: &'a str,
        target: u64,
    },
    Selected(&'a str),
    UserMessage,
    Other,
}

impl<'a> Step<'a> {
    pub fn of(event: &'a Event) -> Self {
        match &event.kind {
            EventKind::HistoryEdited {
                branch_id,
                parent_branch_id,
                message_id,
                target_sequence,
            } => Step::Edited {
                branch: branch_id,
                parent: parent_branch_id,
                message: message_id,
                target: *target_sequence,
            },
            EventKind::HistorySelected { branch_id } => Step::Selected(branch_id),
            _ if is_user_message(event) => Step::UserMessage,
            _ => Step::Other,
        }
    }
}

#[derive(Default)]
struct Branch {
    /// Index and number of each event.
    // shortcut: a branch copies the entries of its beginning; link to the parent if chats with
    // hundreds of edits get slow.
    events: Vec<(usize, u64)>,
    pending: Option<PendingEdit>,
}

/// Builds the tree event by event, so a long journal needs no events in memory.
pub(crate) struct Projector {
    branches: HashMap<String, Branch>,
    current: String,
    messages: HashMap<u64, BranchMessage>,
    variants: BTreeMap<String, Vec<BranchMessage>>,
    destinations: BTreeMap<String, String>,
    count: usize,
}

impl Projector {
    pub fn new() -> Self {
        Self {
            branches: HashMap::from([(ORIGINAL_BRANCH.to_owned(), Branch::default())]),
            current: ORIGINAL_BRANCH.to_owned(),
            messages: HashMap::new(),
            variants: BTreeMap::new(),
            destinations: BTreeMap::new(),
            count: 0,
        }
    }

    /// Adds the next event. Its index is the number of the events before it.
    pub fn push(&mut self, seq: u64, step: &Step<'_>) -> Result<()> {
        let index = self.count;
        self.count += 1;
        match *step {
            Step::Edited {
                branch,
                parent,
                message,
                target,
            } => return self.edit(branch, parent, message, target),
            Step::Selected(branch) => {
                self.remember();
                if !self.branches.contains_key(branch) {
                    return Err(Error::invalid("Unknown conversation branch"));
                }
                self.current = branch.to_owned();
                self.remember();
                return Ok(());
            }
            Step::UserMessage | Step::Other => {}
        }
        let branch = self.current_branch()?;
        branch.events.push((index, seq));
        if matches!(step, Step::UserMessage) {
            let pending = branch.pending.take();
            let own_id = || format!("m_{seq}");
            let (message_id, variant_id) = pending.map_or_else(
                || (own_id(), own_id()),
                |edit| (edit.message_id, edit.variant_id),
            );
            let message = BranchMessage {
                message_id,
                variant_id,
                branch_id: self.current.clone(),
                sequence: seq,
            };
            let family = self.variants.entry(message.message_id.clone());
            family.or_default().push(message.clone());
            self.messages.insert(seq, message);
        }
        Ok(())
    }

    pub fn finish(mut self) -> BranchProjection {
        self.remember();
        let branch = self.branches.remove(&self.current).unwrap_or_default();
        let visible_messages: Vec<BranchMessage> = branch
            .events
            .iter()
            .filter_map(|(_, seq)| self.messages.get(seq).cloned())
            .collect();
        let message_versions = visible_messages
            .iter()
            .map(|message| {
                let family = &self.variants[&message.message_id];
                let place = family
                    .iter()
                    .position(|one| one.variant_id == message.variant_id);
                MessageVersion {
                    message_id: message.message_id.clone(),
                    current: place.map_or(0, |place| place as u64 + 1),
                    variants: family.iter().map(|one| one.variant_id.clone()).collect(),
                    attachments: None,
                }
            })
            .collect();
        BranchProjection {
            selected: branch.events.into_iter().map(|(index, _)| index).collect(),
            branch_id: self.current,
            message_versions,
            visible_messages,
            variants: self.variants,
            destinations: self.destinations,
            pending: branch.pending,
        }
    }

    fn current_branch(&mut self) -> Result<&mut Branch> {
        self.branches
            .get_mut(&self.current)
            .ok_or_else(|| Error::internal("Conversation branch is missing"))
    }

    fn edit(&mut self, branch: &str, parent: &str, message: &str, target: u64) -> Result<()> {
        self.remember();
        let boundary = || Error::invalid("Invalid conversation branch boundary");
        if branch.is_empty() || self.branches.contains_key(branch) {
            return Err(boundary());
        }
        let source = self.branches.get(parent).ok_or_else(boundary)?;
        let end = source.events.iter().position(|(_, seq)| *seq == target);
        let events = source.events[..end.ok_or_else(boundary)?].to_vec();
        let edited = self.messages.get(&target);
        if edited.is_none_or(|edited| edited.message_id != message) {
            return Err(Error::invalid("Invalid edited message identity"));
        }
        let pending = PendingEdit {
            message_id: message.to_owned(),
            variant_id: branch.to_owned(),
            parent_branch_id: parent.to_owned(),
        };
        let edit = Branch {
            events,
            pending: Some(pending),
        };
        self.branches.insert(branch.to_owned(), edit);
        self.current = branch.to_owned();
        Ok(())
    }

    /// The selected branch is where the versions on it can be seen.
    fn remember(&mut self) {
        let Some(branch) = self.branches.get(&self.current) else {
            return;
        };
        for (_, seq) in &branch.events {
            if let Some(message) = self.messages.get(seq) {
                let to = self.destinations.entry(message.variant_id.clone());
                to.insert_entry(self.current.clone());
            }
        }
    }
}
