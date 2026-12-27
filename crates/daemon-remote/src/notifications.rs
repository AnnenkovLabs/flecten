//! What paired devices are told: chats that wait, end or speak, here and on the added computers.

use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, task, time, utf16};
use fl_computers::Connection;
use fl_daemon_core::{Workspace, WorkspaceRegistry};
use fl_proto::agent_ui::{AgentUiAction, AgentUiEvent};
use fl_proto_services::computers::ComputerStatus;
use fl_proto_services::lines::lines_session_id;
use fl_proto_services::remote::{RemotePushKind, RemotePushPayload};
use futures_util::future::join_all;
use serde_json::Value;

use crate::approvals::{Approvals, Asked};
use crate::away::{AwayChats, Watched, payload};
use crate::devices::{Devices, expired};
use crate::http::lock;
use crate::storage::Storage;
use crate::turn::{ChatEvent, Turn};
use crate::web_push::send_push;

const PRESENT_MS: i64 = 120_000;
/// Before the one more try of a send that the network or the push service lost.
const RETRY: Duration = Duration::from_secs(5);

type Turns = Vec<(Weak<Workspace>, std::collections::HashMap<String, Turn>)>;

pub(crate) struct Notifications {
    storage: Arc<Storage>,
    devices: Arc<Devices>,
    active_until: AtomicI64,
    stopping: Mutex<Abort>,
    turns: Mutex<Turns>,
    away: Mutex<AwayChats>,
    pub approvals: Arc<Approvals>,
}

fn encode(text: &str) -> String {
    fl_base::strings::encode_uri_component(text)
}

fn chat_url(cwd: &str, session: &str) -> String {
    format!("/?project={}&session={}", encode(cwd), encode(session))
}

impl Notifications {
    pub(crate) fn new(storage: Arc<Storage>, devices: Arc<Devices>) -> Arc<Self> {
        Arc::new(Self {
            storage,
            devices,
            active_until: AtomicI64::new(0),
            stopping: Mutex::new(Abort::new()),
            turns: Mutex::default(),
            away: Mutex::default(),
            approvals: Arc::default(),
        })
    }

    /// Something changed on the added computers; chats there are only known from their activity.
    pub(crate) fn computers(
        self: &Arc<Self>,
        connections: &[Arc<Connection>],
        registry: &Arc<WorkspaceRegistry>,
    ) {
        let watched: Vec<Watched> = connections
            .iter()
            .map(|connection| {
                let (revision, activity) = connection.activity();
                Watched {
                    id: connection.id().to_owned(),
                    name: connection.name(),
                    online: connection.status() == ComputerStatus::Online,
                    epoch: connection.peer_epoch(),
                    revision,
                    activity,
                    projects: connection.projects(),
                }
            })
            .collect();
        for notice in lock(&self.away).check(&watched, time::now_ms()) {
            let this = Arc::clone(self);
            let registry = Arc::clone(registry);
            task::spawn(
                "away notice",
                Box::pin(async move {
                    if let Some(found) = payload(&registry, &this.approvals, notice).await {
                        this.deliver(found);
                    }
                }),
            );
        }
    }

    /// The person sits at the desktop, or left it.
    pub(crate) fn presence(&self, active: bool) {
        let until = if active {
            time::now_ms() + PRESENT_MS
        } else {
            0
        };
        self.active_until.store(until, Ordering::Relaxed);
    }

    /// One message a runtime of this computer sent.
    pub(crate) fn observe(self: &Arc<Self>, workspace: &Arc<Workspace>, message: &JsonObject) {
        let kind = message.get("type").and_then(Value::as_str);
        if kind == Some("agent.ui") {
            self.asked_to_notify(workspace, message);
            return;
        }
        if workspace.is_lines_home() {
            let text = |key: &str| message.get(key).and_then(Value::as_str);
            if kind == Some("lines.push")
                && let (Some(body), Some(line), Some(name)) =
                    (text("text"), text("lineId"), text("name"))
            {
                // An approval is told as one; it is answered in the chat, so it has no buttons.
                let kind = match text("kind") {
                    Some("approval") => RemotePushKind::Approval,
                    _ => RemotePushKind::Message,
                };
                self.deliver(RemotePushPayload {
                    kind,
                    chat: name.to_owned(),
                    project: "Lines".into(),
                    text: Some(utf16::head(body, 200).to_owned()),
                    url: chat_url(workspace.cwd(), &lines_session_id(line)),
                    approval: None,
                });
            }
            return;
        }
        if kind == Some("response") {
            self.titles(workspace, message);
            return;
        }
        let Some(session) = message.get("sessionId").and_then(Value::as_str) else {
            return;
        };
        let Ok(event) = fl_base::json::from_value::<ChatEvent>(Value::Object(message.clone()))
        else {
            return;
        };
        let found = self.turn(workspace, session, |turn| {
            turn.update(event)
                .map(|kind| self.compose(kind, workspace, session, Some(turn), None))
        });
        if let Some(found) = found {
            self.deliver(found);
        }
    }

    fn turn<T>(
        &self,
        workspace: &Arc<Workspace>,
        session: &str,
        work: impl FnOnce(&mut Turn) -> T,
    ) -> T {
        let mut turns = lock(&self.turns);
        turns.retain(|(known, _)| known.strong_count() > 0);
        let at = turns
            .iter()
            .position(|(known, _)| known.as_ptr() == Arc::as_ptr(workspace))
            .unwrap_or_else(|| {
                turns.push((Arc::downgrade(workspace), Default::default()));
                turns.len() - 1
            });
        work(turns[at].1.entry(session.to_owned()).or_default())
    }

    fn titles(&self, workspace: &Arc<Workspace>, message: &JsonObject) {
        let sessions = message.get("sessions").and_then(Value::as_array);
        let named: Option<Vec<(&str, &str)>> = sessions.and_then(|sessions| {
            sessions
                .iter()
                .map(|session| Some((session["id"].as_str()?, session["title"].as_str()?)))
                .collect()
        });
        for (id, title) in named.unwrap_or_default() {
            self.turn(workspace, id, |turn| title.clone_into(&mut turn.title));
        }
    }

    /// `notify_user` reaches paired phones as well as the desktop window.
    fn asked_to_notify(self: &Arc<Self>, workspace: &Arc<Workspace>, message: &JsonObject) {
        let Ok(event) = fl_base::json::from_value::<AgentUiEvent>(Value::Object(message.clone()))
        else {
            return;
        };
        let AgentUiAction::Notify { message, .. } = event.action else {
            return;
        };
        let session = event.session_id;
        let found = self.turn(workspace, &session, |turn| {
            self.compose(
                RemotePushKind::Notify,
                workspace,
                &session,
                Some(turn),
                Some(&message),
            )
        });
        self.deliver(found);
    }

    fn compose(
        &self,
        kind: RemotePushKind,
        workspace: &Workspace,
        session: &str,
        turn: Option<&Turn>,
        text: Option<&str>,
    ) -> RemotePushPayload {
        let cwd = workspace.cwd();
        let asked = turn
            .and_then(|turn| turn.asked.as_ref())
            .filter(|_| kind == RemotePushKind::Approval);
        let approval = asked.and_then(|asked| {
            let at = Asked {
                computer: None,
                cwd: cwd.to_owned(),
                projectless: workspace.projectless(),
                session_id: session.to_owned(),
            };
            self.approvals.offer(&asked.id, asked.guarded(), at)
        });
        let chat = turn
            .into_iter()
            .flat_map(|turn| [&turn.title, &turn.prompt])
            .find(|name| !name.is_empty())
            .map_or("Flecten", String::as_str);
        let project = if workspace.projectless() {
            "Chat".to_owned()
        } else {
            let name = Path::new(cwd)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            utf16::head(&name, 120).to_owned()
        };
        RemotePushPayload {
            kind,
            approval,
            chat: utf16::head(chat, 120).to_owned(),
            project,
            text: text.map(|text| utf16::head(text, 200).to_owned()),
            url: chat_url(cwd, session),
        }
    }

    /// Nothing goes out while remote control is off or the person sits at the desktop.
    fn deliver(self: &Arc<Self>, payload: RemotePushPayload) {
        let present = self.active_until.load(Ordering::Relaxed) > time::now_ms();
        if self.storage.config().enabled && !present {
            let sent = self.send(payload, false);
            task::spawn(
                "web push",
                Box::pin(async move {
                    sent.await;
                }),
            );
        }
    }

    /// Sends to every subscribed device that does not look at the app; a test reaches all. Gives
    /// how many the push services took.
    pub(crate) fn send(
        self: &Arc<Self>,
        payload: RemotePushPayload,
        test: bool,
    ) -> BoxFuture<'static, usize> {
        let this = Arc::clone(self);
        let signal = lock(&self.stopping).clone();
        Box::pin(async move {
            let Some(vapid) = this.storage.secrets().vapid else {
                return 0;
            };
            let sends = this.storage.devices().into_iter().map(|device| {
                let (this, vapid, payload, signal) = (&this, &vapid, &payload, &signal);
                async move {
                    let subscription = device.push.clone()?;
                    // One that may no longer sign in was lost or sold: it goes and hears nothing.
                    if expired(&device, time::now_ms()) {
                        this.devices.revoke(&device.id).await.ok()?;
                        return None;
                    }
                    if !test && this.devices.visible(&device.id) {
                        return None;
                    }
                    let mut status = send_push(&subscription, payload, vapid, signal).await;
                    if status.as_ref().map_or(true, |status| *status >= 500) {
                        signal.sleep(RETRY).await.ok()?;
                        status = send_push(&subscription, payload, vapid, signal).await;
                    }
                    let status = status.ok()?;
                    let same = this.storage.device(&device.id).and_then(|now| now.push)
                        == Some(subscription);
                    if (status == 404 || status == 410) && same {
                        this.devices.push(&device.id, None).await.ok()?;
                    }
                    (200..300).contains(&status).then_some(())
                }
            });
            join_all(sends).await.into_iter().flatten().count()
        })
    }

    /// Cuts the sends in flight.
    pub(crate) fn stop(&self) {
        let mut stopping = lock(&self.stopping);
        stopping.abort(fl_base::Error::cancelled());
        *stopping = Abort::new();
    }
}
