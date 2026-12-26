//! Delivery of messages and who may talk to whom.

use fl_base::hash::uuid;
use fl_base::time::now_ms;
use fl_base::{Error, Result};
use fl_proto::subagents::{
    AgentMessage, ChatPost, ChatTarget, Participant, SubagentUpdate, dialogue,
};
use serde_json::{Value, json};

use super::letters::{PARENT, TEAM};
use super::state::State;

/// A message on its way.
pub(super) struct Draft<'a> {
    pub from: Participant,
    pub to: Participant,
    pub also_to: Option<Participant>,
    pub text: &'a str,
    pub reply_to: Option<&'a str>,
}

impl State {
    /// Sends what the person wrote. The interface names a chat, never a sender or a list of sides.
    pub fn post(&mut self, post: &ChatPost) -> Result<Value> {
        let from = participant("user", "User");
        let reply_to = post.reply_to.as_deref();
        let ChatTarget::Direct { ids } = &post.target else {
            let members = self.active_team()?;
            let known = |id: &String| self.knows(id, reply_to, |m| dialogue(m).is_none());
            if reply_to.is_some() && !members.iter().any(known) {
                return Err(Error::invalid("Unknown team message."));
            }
            let to = participant(TEAM, "Team");
            return self.deliver(
                &members,
                Draft {
                    from,
                    to,
                    also_to: None,
                    text: &post.text,
                    reply_to,
                },
            );
        };
        let [first, second] = ids;
        let (Some(to), Some(also_to)) = (self.side(first), self.side(second)) else {
            return Err(Error::invalid("Unknown dialogue."));
        };
        if first == second {
            return Err(Error::invalid("Unknown dialogue."));
        }
        if !self.reachable(first, second) {
            return Err(Error::invalid("Peer messaging is disabled."));
        }
        if reply_to.is_some() && !self.knows(first, reply_to, |m| belongs(m, first, second)) {
            return Err(foreign_reply());
        }
        let draft = Draft {
            from,
            to,
            also_to: Some(also_to),
            text: &post.text,
            reply_to,
        };
        self.deliver(ids, draft)
    }

    pub fn side(&self, id: &str) -> Option<Participant> {
        if id == PARENT {
            return Some(participant(PARENT, "Parent"));
        }
        self.tasks
            .get(id)
            .map(|task| participant(id, &task.info.name))
    }

    pub fn open(&self, id: &str) -> bool {
        self.letters(id).is_some_and(|letters| !letters.closed)
    }

    pub fn reachable(&self, from: &str, to: &str) -> bool {
        let peers = |id| self.letters(id).is_some_and(|letters| letters.peers);
        from == PARENT || to == PARENT || (peers(from) && peers(to))
    }

    /// Everybody who reads messages to the team.
    pub fn active_team(&self) -> Result<Vec<String>> {
        let sides = std::iter::once((PARENT, &self.parent)).chain(
            self.tasks
                .values()
                .map(|task| (task.info.id.as_str(), &task.letters)),
        );
        let members: Vec<String> = sides
            .filter(|(_, letters)| !letters.closed && letters.peers)
            .map(|(id, _)| id.to_owned())
            .collect();
        if members.len() < 2 {
            return Err(Error::invalid("No active team members."));
        }
        Ok(members)
    }

    /// Whether a side has the message `id` in a chat that `fits`.
    pub fn knows(
        &self,
        side: &str,
        id: Option<&str>,
        fits: impl Fn(&AgentMessage) -> bool,
    ) -> bool {
        self.letters(side).is_some_and(|letters| {
            letters
                .history
                .iter()
                .any(|message| Some(message.id.as_str()) == id && fits(message))
        })
    }

    pub fn deliver(&mut self, members: &[String], draft: Draft<'_>) -> Result<Value> {
        if !members.iter().all(|id| self.open(id)) {
            return Err(Error::invalid("Recipient is no longer running."));
        }
        let message = AgentMessage {
            id: uuid(),
            from: draft.from,
            to: draft.to,
            also_to: draft.also_to,
            sent_at: now_ms(),
            text: draft.text.to_owned(),
            reply_to: draft.reply_to.map(str::to_owned),
        };
        for id in members {
            if let Some(letters) = self.letters_mut(id) {
                letters.record(message.clone(), *id != message.from.id);
            }
        }
        for id in members {
            self.publish(
                id,
                SubagentUpdate::Message {
                    message: Box::new(message.clone()),
                },
            );
        }
        Ok(json!({"id": message.id, "to": message.to, "state": "queued"}))
    }
}

pub(super) fn participant(id: &str, name: &str) -> Participant {
    Participant {
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

/// Whether a message is part of the dialogue of two sides, or of the team chat.
pub(super) fn belongs(message: &AgentMessage, first: &str, second: &str) -> bool {
    match dialogue(message) {
        Some(pair) => [first, second]
            .iter()
            .all(|id| pair.iter().any(|side| side.id == *id)),
        None => second == TEAM,
    }
}

pub(super) fn foreign_reply() -> Error {
    Error::invalid("Reply target must belong to this dialogue.")
}
