//! Which events of a session start or end a choice of skills.

use fl_events::Event;
use fl_events::event::{EventKind, RunRole};
use fl_proto::actor::Actor;

use crate::schema::SkillSource;
use crate::scout::Speaker;
use crate::selector::{
    MAX_RECEIVERS, Next, Receiver, Request, SCOUT_TIMEOUT, SINGLE_RECIPIENT, SkillScout,
    WORKER_RECIPIENT,
};

impl SkillScout {
    /// Looks at an event of a session; a new message starts a choice for it.
    pub fn note(&self, event: &Event) {
        if self.inner.state().disposed {
            return;
        }
        let session = event.session_id.as_str();
        match &event.kind {
            EventKind::WorkerEvent { event: inner } => {
                // Twin sent the work back: the correction may need know-how the first attempt lacked.
                if let EventKind::SessionStarted(started) = &inner.kind
                    && started.actor == Some(Actor::Twin)
                {
                    self.consider(Next {
                        owner: session,
                        id: inner.session_id.clone(),
                        recipient: WORKER_RECIPIENT,
                        title: "Correction after review",
                        text: &started.prompt,
                        message: None,
                    });
                }
            }
            EventKind::SessionStarted(started) => {
                let harness =
                    [started.internal, started.resumed, started.continuation].contains(&Some(true));
                if harness || fl_base::strings::trim(&started.prompt).is_empty() {
                    return;
                }
                let worker = started.role == Some(RunRole::Talker);
                self.consider(Next {
                    owner: session,
                    id: if worker {
                        format!("{session}_worker")
                    } else {
                        session.to_owned()
                    },
                    recipient: if worker {
                        WORKER_RECIPIENT
                    } else {
                        SINGLE_RECIPIENT
                    },
                    title: match started.actor {
                        Some(Actor::Twin) => "Correction after review",
                        Some(Actor::Agent) => "Task from another chat",
                        _ => "New user message",
                    },
                    text: &started.prompt,
                    message: Some(&started.prompt),
                });
                if started.actor != Some(Actor::Agent) {
                    self.remember(session, Speaker::User, &started.prompt);
                }
            }
            EventKind::SteerApplied(steer) => {
                let worker_id = format!("{session}_worker");
                let worker = self.inner.state().receivers.contains_key(&worker_id);
                self.consider(Next {
                    owner: session,
                    id: if worker {
                        worker_id
                    } else {
                        session.to_owned()
                    },
                    recipient: if worker {
                        WORKER_RECIPIENT
                    } else {
                        SINGLE_RECIPIENT
                    },
                    title: if steer.actor == Some(Actor::Agent) {
                        "Message from another chat"
                    } else {
                        "New user message during the work"
                    },
                    text: &steer.text,
                    message: Some(&steer.text),
                });
                if steer.actor != Some(Actor::Agent) {
                    self.remember(session, Speaker::User, &steer.text);
                }
            }
            EventKind::MessageFinished(message) => {
                let text = message.summary.as_ref().unwrap_or(&message.text);
                self.remember(session, Speaker::Assistant, text);
            }
            EventKind::SessionFinished { .. } => {
                self.inner.state().receivers.shift_remove(session);
            }
            EventKind::HistoryEdited { .. } | EventKind::HistorySelected { .. } => {
                let mut state = self.inner.state();
                state.receivers.shift_remove(session);
                state.receivers.shift_remove(&format!("{session}_worker"));
                state.conversations.forget(session);
            }
            _ => {}
        }
    }

    fn remember(&self, session_id: &str, role: Speaker, text: &str) {
        self.inner.state().conversations.add(session_id, role, text);
    }

    fn consider(&self, next: Next<'_>) {
        let wanted = self.inner.deps.enabled()
            // The skills bundled with the app cover the app itself and stay available by name.
            && self
                .inner
                .deps
                .skills()
                .iter()
                .any(|skill| skill.source != SkillSource::Builtin);
        let search = wanted.then(|| self.tasks.abort().child());
        let mut state = self.inner.state();
        state.serial += 1;
        let serial = state.serial;
        state.receivers.shift_remove(&next.id);
        state.receivers.insert(
            next.id.clone(),
            Receiver {
                serial,
                owner: next.owner.to_owned(),
                recipient: next.recipient,
                search: search.clone(),
                picks: Vec::new(),
            },
        );
        while state.receivers.len() > MAX_RECEIVERS {
            state.receivers.shift_remove_index(0);
        }
        let Some(search) = search else {
            return;
        };
        let request = Request {
            owner: next.owner.to_owned(),
            id: next.id.clone(),
            recipient: next.recipient,
            title: next.title,
            text: next.text.to_owned(),
            message: next.message.map(str::to_owned),
            known: state.conversations.known(next.owner),
        };
        drop(state);
        let inner = self.inner.clone();
        let id = next.id;
        self.tasks.spawn(
            "skill scout",
            Box::pin(async move {
                let signal = search.with_timeout(SCOUT_TIMEOUT);
                // The choice is an addition: the agent still sees the catalog and can load skills.
                let Ok(picks) = inner.select(request, &signal).await else {
                    return;
                };
                let mut state = inner.state();
                let receiver = state.receivers.get_mut(&id);
                if let Some(receiver) = receiver.filter(|r| r.serial == serial) {
                    receiver.picks = picks;
                }
            }),
        );
    }
}
