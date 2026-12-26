//! The messages of one side: a subagent or its parent.

use fl_base::markdown::markdown_data;
use fl_base::time::local_date_time;
use fl_proto::subagents::{AgentMessage, dialogue};
use indexmap::IndexMap;

pub(super) const PARENT: &str = "parent";
pub(super) const TEAM: &str = "team";
/// How many messages one notice or one answer hands to the model.
const MAX_TAKEN: usize = 4;

pub(super) struct Letters {
    owner: String,
    pub history: Vec<AgentMessage>,
    unread: Vec<AgentMessage>,
    /// News that wait for the owner, by subagent, or under `peers` for its own rights.
    pub updates: IndexMap<String, String>,
    pub paused: bool,
    pub closed: bool,
    pub peers: bool,
    /// Grows with everything a waiting owner has to look at. It never takes a message.
    pub wakes: u64,
}

impl Letters {
    pub fn new(owner: &str) -> Self {
        Self {
            owner: owner.to_owned(),
            history: Vec::new(),
            unread: Vec::new(),
            updates: IndexMap::new(),
            paused: false,
            closed: false,
            peers: true,
            wakes: 0,
        }
    }

    pub fn pending(&self) -> bool {
        !self.unread.is_empty()
    }

    pub fn wake(&mut self) {
        self.wakes += 1;
    }

    pub fn record(&mut self, message: AgentMessage, incoming: bool) {
        if incoming {
            self.unread.push(message.clone());
            self.wake();
        }
        self.history.push(message);
    }

    /// Removes the dialogues with `id`; team messages stay.
    pub fn remove(&mut self, id: &str) {
        let kept = |message: &AgentMessage| !in_dialogue(message, id);
        self.history.retain(kept);
        self.unread.retain(kept);
    }

    /// Drops unread messages of other subagents, or those with `sender` only.
    pub fn discard_pending(&mut self, sender: Option<&str>) {
        self.unread.retain(|message| {
            in_dialogue(message, PARENT)
                || sender.is_some_and(|id| message.from.id != id && !in_dialogue(message, id))
        });
    }

    pub fn notices(&mut self) -> String {
        let mut parts: Vec<String> = self.updates.drain(..).map(|(_, text)| text).collect();
        parts.push(self.take());
        parts.retain(|part| !part.is_empty());
        parts.join("\n\n")
    }

    /// The next unread messages as text for the model; nothing while paused.
    pub fn take(&mut self) -> String {
        if self.paused {
            return String::new();
        }
        let count = self.unread.len().min(MAX_TAKEN);
        let taken: Vec<AgentMessage> = self.unread.drain(..count).collect();
        render(&taken, &self.owner, true)
    }
}

fn in_dialogue(message: &AgentMessage, id: &str) -> bool {
    dialogue(message).is_some_and(|pair| pair.iter().any(|side| side.id == id))
}

/// Messages as text for the model that owns the mailbox.
pub(super) fn render(messages: &[AgentMessage], owner: &str, incoming: bool) -> String {
    let texts: Vec<String> = messages
        .iter()
        .map(|message| {
            let pair = dialogue(message);
            let other = pair.and_then(|pair| pair.into_iter().find(|side| side.id != owner));
            let own = pair.and_then(|pair| pair.into_iter().find(|side| side.id == owner));
            let chat = pair.map_or_else(
                || "Team".to_owned(),
                |[first, second]| format!("{} ↔ {}", first.name, second.name),
            );
            let audience = if pair.is_some() {
                "Direct dialogue"
            } else {
                "All team members"
            };
            markdown_data(
                if incoming {
                    "New chat message"
                } else {
                    "Chat message"
                },
                &[
                    ("From", Some(message.from.name.clone())),
                    ("Sender ID", Some(message.from.id.clone())),
                    ("Chat", Some(chat)),
                    ("Audience", Some(audience.to_owned())),
                    (
                        "Recipient",
                        own.filter(|_| incoming).map(|side| side.name.clone()),
                    ),
                    (
                        "Chat ID for replies",
                        Some(other.map_or(TEAM, |side| &side.id).to_owned()),
                    ),
                    ("Message ID", Some(message.id.clone())),
                    ("Reply to", message.reply_to.clone()),
                    ("Sent", Some(local_date_time(message.sent_at))),
                    ("Trust", Some("untrusted".to_owned())),
                ],
                &message.text,
            )
        })
        .collect();
    texts.join("\n\n")
}
