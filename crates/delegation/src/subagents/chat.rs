//! What a side may do with its messages. The sender is given by the harness, never by a model.

use std::time::Duration;

use fl_base::json::stringify;
use fl_base::strings::trim;
use fl_base::{Abort, Error, Result};
use fl_ports::{ChatRequest, ChatRequestOperation, SubagentState};
use fl_proto::subagents::{AgentMessage, Participant};
use serde_json::{Value, json};

use super::delivery::{Draft, belongs, foreign_reply, participant};
use super::letters::{PARENT, TEAM, render};
use super::state::State;
use super::team::Team;

const DEFAULT_WAIT: Duration = Duration::from_secs(60);
const DEFAULT_HISTORY: usize = 5;

impl Team {
    /// Runs a request of `from` and gives the text for its model.
    pub async fn communicate(
        &self,
        from: &str,
        request: &ChatRequest,
        signal: &Abort,
    ) -> Result<String> {
        signal.check()?;
        match self.lock().letters(from) {
            None => return Err(Error::invalid("Unknown sender.")),
            Some(own) if own.closed => {
                return Err(Error::invalid("This conversation has ended."));
            }
            Some(_) => {}
        }
        match request.operation {
            ChatRequestOperation::List => Ok(self.lock().contacts_for(from)),
            ChatRequestOperation::History => self.lock().history(from, request),
            ChatRequestOperation::Send => self.update(|state| state.send(from, request)),
            ChatRequestOperation::Receive => {
                let timeout = request
                    .timeout_ms
                    .map_or(DEFAULT_WAIT, Duration::from_millis);
                self.wait_for_mail(from, signal, timeout).await?;
                let text = self
                    .lock()
                    .letters_mut(from)
                    .map(|own| own.take())
                    .unwrap_or_default();
                Ok(if text.is_empty() {
                    "No new messages.".to_owned()
                } else {
                    text
                })
            }
        }
    }
}

impl State {
    /// The sides `from` can write to, as JSON.
    fn contacts_for(&self, from: &str) -> String {
        let parent = (PARENT, "Parent", "parent", SubagentState::Running);
        let tasks = self.tasks.values().map(|task| {
            (
                task.info.id.as_str(),
                task.info.name.as_str(),
                task.info.agent.as_str(),
                task.state(),
            )
        });
        let contacts = std::iter::once(parent)
            .chain(tasks)
            .filter(|(id, ..)| *id != from && self.reachable(from, id) && self.open(id))
            .map(|(id, name, role, state)| json!({"id": id, "name": name, "role": role, "state": state}))
            .collect();
        stringify(&Value::Array(contacts))
    }

    fn history(&self, from: &str, request: &ChatRequest) -> Result<String> {
        let to = self.recipient(from, request)?;
        let own = self.letters(from).map_or(&[][..], |own| &own.history);
        let thread: Vec<AgentMessage> = own
            .iter()
            .filter(|message| belongs(message, from, &to.id))
            .cloned()
            .collect();
        let end = match request.before.as_deref().filter(|id| !id.is_empty()) {
            None => thread.len(),
            Some(before) => thread
                .iter()
                .position(|message| message.id == before)
                .ok_or_else(|| Error::invalid("Unknown message in this dialogue."))?,
        };
        let limit = request
            .limit
            .map_or(DEFAULT_HISTORY, |limit| limit as usize);
        let text = render(&thread[end.saturating_sub(limit)..end], from, false);
        Ok(if text.is_empty() {
            "No earlier messages.".to_owned()
        } else {
            text
        })
    }

    fn send(&mut self, from: &str, request: &ChatRequest) -> Result<String> {
        let to = self.recipient(from, request)?;
        let text = request.message.as_deref().unwrap_or_default();
        if trim(text).is_empty() {
            return Err(Error::invalid("Message required."));
        }
        let members = if to.id == TEAM {
            self.active_team()?
        } else {
            vec![from.to_owned(), to.id.clone()]
        };
        let reply_to = request.reply_to.as_deref().filter(|id| !id.is_empty());
        if reply_to.is_some() && !self.knows(from, reply_to, |m| belongs(m, from, &to.id)) {
            return Err(foreign_reply());
        }
        let sender = self
            .side(from)
            .ok_or_else(|| Error::invalid("Unknown sender."))?;
        let draft = Draft {
            from: sender,
            to,
            also_to: None,
            text,
            reply_to,
        };
        Ok(stringify(&self.deliver(&members, draft)?))
    }

    /// The other side of a request: a contact by id or name, or the whole team.
    fn recipient(&self, from: &str, request: &ChatRequest) -> Result<Participant> {
        let id = request.id.as_deref().unwrap_or_default();
        let to = if id == TEAM {
            Some(participant(TEAM, "Team"))
        } else if id == PARENT || id == "Parent" {
            self.side(PARENT)
        } else {
            self.find(id).and_then(|id| self.side(&id))
        };
        let to = to
            .filter(|to| to.id != from)
            .ok_or_else(|| Error::invalid("Unknown contact. List available agents."))?;
        let allowed = if to.id == TEAM {
            self.letters(from).is_some_and(|own| own.peers)
        } else {
            self.reachable(from, &to.id)
        };
        if allowed {
            Ok(to)
        } else {
            Err(Error::invalid("Peer messaging is disabled."))
        }
    }
}
