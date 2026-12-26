//! Turns what the added computers say they are doing into notifications.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{json, utf16};
use fl_daemon_core::WorkspaceRegistry;
use fl_ports::CommandInput;
use fl_proto::session_state::{SessionPhase, SessionState};
use fl_proto_services::computers::{ComputerActivity, ComputerProject};
use fl_proto_services::remote::{RemotePushKind, RemotePushPayload};
use serde_json::{Value, json};

use crate::approvals::{Approvals, Asked};
use crate::turn::Approval;

/// After a longer outage, what finished meanwhile is no longer news.
const STALE_MS: i64 = 120_000;
const LOOK: Duration = Duration::from_secs(20);

/// One added computer as it is right now.
pub(crate) struct Watched {
    pub id: String,
    pub name: String,
    pub online: bool,
    pub epoch: String,
    /// Grows whenever the computer reports what it is doing.
    pub revision: u64,
    pub activity: Vec<ComputerActivity>,
    pub projects: Vec<ComputerProject>,
}

type ChatKey = (String, String);

#[derive(Default)]
struct Seen {
    revision: Option<u64>,
    epoch: String,
    chats: Option<HashMap<ChatKey, ComputerActivity>>,
    down_at: Option<i64>,
    /// Notices whose chat the folder list does not show yet, so what kind of chat it is is unknown.
    unlisted: Vec<(RemotePushKind, ComputerActivity, i64)>,
}

fn key_of(chat: &ComputerActivity) -> ChatKey {
    (chat.cwd.clone(), chat.session_id.clone())
}

/// A notice whose chat is known, ready to be looked at and sent.
#[derive(Debug)]
pub(crate) struct Notice {
    pub kind: RemotePushKind,
    pub computer: String,
    pub computer_name: String,
    pub cwd: String,
    pub session_id: String,
    pub folder: String,
    pub projectless: bool,
    pub title: String,
}

#[derive(Default)]
pub(crate) struct AwayChats {
    seen: HashMap<String, Seen>,
}

impl Seen {
    fn note(&mut self, kind: RemotePushKind, chat: &ComputerActivity, now: i64) {
        let key = key_of(chat);
        self.unlisted
            .retain(|(known, other, _)| *known != kind || key_of(other) != key);
        self.unlisted.push((kind, chat.clone(), now));
    }

    fn compare(&mut self, computer: &Watched, now: i64) {
        // A restarted daemon knows nothing of before: it counts as a first sight.
        let before = self.chats.take().filter(|_| self.epoch == computer.epoch);
        let late = self.down_at.is_some_and(|down| now - down > STALE_MS);
        let chats: HashMap<ChatKey, ComputerActivity> = computer
            .activity
            .iter()
            .map(|chat| (key_of(chat), chat.clone()))
            .collect();
        self.revision = Some(computer.revision);
        self.epoch.clone_from(&computer.epoch);
        self.down_at = None;
        match &before {
            None => self.unlisted.clear(),
            Some(before) => {
                for chat in &computer.activity {
                    let was = before.get(&key_of(chat));
                    if chat.approvals > was.map_or(0, |was| was.approvals) {
                        self.note(RemotePushKind::Approval, chat, now);
                    } else if chat.questions > was.map_or(0, |was| was.questions) {
                        self.note(RemotePushKind::Question, chat, now);
                    }
                }
                if !late {
                    for (key, was) in before {
                        if was.running && !chats.get(key).is_some_and(|chat| chat.running) {
                            self.note(RemotePushKind::Done, was, now);
                        }
                    }
                }
            }
        }
        self.chats = Some(chats);
    }

    /// Gives what the list can already judge; the rest waits for the next list.
    fn decide(&mut self, computer: &Watched, now: i64, out: &mut Vec<Notice>) {
        let chats = self.chats.as_ref();
        self.unlisted.retain(|(kind, chat, since)| {
            let open = chats.and_then(|chats| chats.get(&key_of(chat)));
            // A wait lasts while it is open; a finished run is news for two minutes only.
            let over = match kind {
                RemotePushKind::Done => now - since > STALE_MS,
                RemotePushKind::Approval => open.is_none_or(|open| open.approvals == 0),
                _ => open.is_none_or(|open| open.questions == 0),
            };
            if over {
                return false;
            }
            // Only folders that computer lists can be opened from the phone.
            let Some(folder) = computer.projects.iter().find(|p| p.path == chat.cwd) else {
                return true;
            };
            let Some(listed) = folder.sessions.iter().find(|s| s.id == chat.session_id) else {
                return true;
            };
            let Some(summary) = Summary::read(&listed.extra) else {
                return false;
            };
            if !summary.silent(*kind) {
                out.push(Notice {
                    kind: *kind,
                    computer: computer.id.clone(),
                    computer_name: computer.name.clone(),
                    cwd: chat.cwd.clone(),
                    session_id: chat.session_id.clone(),
                    folder: folder.name.clone(),
                    projectless: folder.project_root.is_none(),
                    title: summary.name(),
                });
            }
            false
        });
    }
}

struct Summary {
    title: String,
    last_prompt: String,
    started: bool,
    of_line: bool,
}

impl Summary {
    fn read(fields: &serde_json::Map<String, Value>) -> Option<Self> {
        let text = |key: &str| match fields.get(key) {
            None => Some(String::new()),
            Some(Value::String(text)) => Some(text.clone()),
            Some(_) => None,
        };
        Some(Self {
            title: text("title")?,
            last_prompt: text("lastPrompt")?,
            started: fields.contains_key("startedBy"),
            of_line: text("origin")? == "lines",
        })
    }

    /// The rule of local chats, read from the summary: a task of a line asks the person through its
    /// line, and a chat another chat runs reports to that one except for approvals. Workers have
    /// no activity of their own. A summary does not tell a twin's run.
    fn silent(&self, kind: RemotePushKind) -> bool {
        if kind == RemotePushKind::Approval {
            self.of_line
        } else {
            self.started
        }
    }

    fn name(&self) -> String {
        [&self.title, &self.last_prompt]
            .into_iter()
            .find(|text| !text.is_empty())
            .map_or_else(|| "Flecten".into(), Clone::clone)
    }
}

impl AwayChats {
    /// Called on every change of the added computers.
    pub(crate) fn check(&mut self, computers: &[Watched], now: i64) -> Vec<Notice> {
        let mut notices = Vec::new();
        for computer in computers {
            let seen = self.seen.entry(computer.id.clone()).or_default();
            if !computer.online {
                // What a lost link leaves behind says nothing about the chats.
                seen.revision = Some(computer.revision);
                if seen.chats.is_some() {
                    seen.down_at.get_or_insert(now);
                }
                continue;
            }
            if seen.revision != Some(computer.revision) {
                seen.compare(computer, now);
            }
            seen.decide(computer, now, &mut notices);
        }
        self.seen
            .retain(|id, _| computers.iter().any(|computer| computer.id == *id));
        notices
    }
}

/// The chat's state over there; nothing when it cannot be asked, and the notice goes without it.
async fn look(registry: &Arc<WorkspaceRegistry>, notice: &Notice) -> Option<SessionState> {
    let folder = json!({
        "cwd": notice.cwd, "projectless": notice.projectless, "location": notice.computer,
    });
    let workspace = registry.open(folder).ok()?;
    let command = CommandInput::parse(json!({ "type": "status", "sessionId": notice.session_id }));
    let line = workspace.request(command.ok()?, LOOK, None).await.ok()?;
    let mut reply = json::parse(&line).ok()?;
    fl_base::json::from_value(reply.get_mut("state")?.take()).ok()
}

/// The notification of a notice; `None` when the run turns out not to be over or was stopped.
pub(crate) async fn payload(
    registry: &Arc<WorkspaceRegistry>,
    approvals: &Approvals,
    notice: Notice,
) -> Option<RemotePushPayload> {
    // The counts say nothing of how a run ended or what is asked, so the chat's state does.
    let state = if notice.kind == RemotePushKind::Question {
        None
    } else {
        look(registry, &notice).await
    };
    let done = notice.kind == RemotePushKind::Done;
    let phase = state.as_ref().map(|state| state.phase);
    let running = state.as_ref().is_some_and(|state| state.running);
    if done && (running || phase == Some(SessionPhase::Stopped)) {
        return None;
    }
    let asked = state
        .as_ref()
        .filter(|_| notice.kind == RemotePushKind::Approval)
        .and_then(|state| state.approvals.last());
    let approval = asked.and_then(|asked| {
        let asked = Approval {
            id: asked.id.clone(),
            human_only: asked.human_only,
            risks: asked
                .risks
                .as_ref()
                .map(|risks| vec![Value::Null; risks.len()]),
        };
        approvals.offer(
            &asked.id,
            asked.guarded(),
            Asked {
                computer: Some(notice.computer.clone()),
                cwd: notice.cwd.clone(),
                projectless: notice.projectless,
                session_id: notice.session_id.clone(),
            },
        )
    });
    let folder = if notice.projectless {
        "Chat"
    } else {
        &notice.folder
    };
    let project = format!("{folder}, {}", notice.computer_name);
    let encode = fl_base::strings::encode_uri_component;
    Some(RemotePushPayload {
        kind: if done && phase == Some(SessionPhase::Failed) {
            RemotePushKind::Failed
        } else {
            notice.kind
        },
        text: None,
        chat: utf16::head(&notice.title, 120).to_owned(),
        project: utf16::head(&project, 120).to_owned(),
        url: format!(
            "/?project={}&session={}&computer={}",
            encode(&notice.cwd),
            encode(&notice.session_id),
            notice.computer
        ),
        approval,
    })
}
