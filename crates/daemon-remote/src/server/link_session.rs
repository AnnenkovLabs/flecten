//! One connection to the server after the other, and what the server asks over it.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::{self, JsonObject};
use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Error, Result, task};
use fl_daemon_core::command_timeout;
use fl_ports::CommandInput;
use fl_proto_services::remote::REMOTE_COOKIE;
use fl_proto_services::server::{LINK_CALLS, LinkFrame, LinkStatus};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::{Instant, interval_at, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::hub_frames as frames;
use super::link_client::{CONNECT, LinkClient};
use crate::http::{client, install_tls, lock};

const PING: Duration = Duration::from_secs(25);
const BACKOFF_SECONDS: [u64; 5] = [1, 2, 4, 8, 30];

enum Outcome {
    /// The server removed this computer; nothing is tried again.
    Refused,
    Closed,
    Failed,
}

/// Keeps the link up until `stop`, waiting longer after every failed attempt.
pub(crate) fn keep_up(link: Arc<LinkClient>, stop: Abort) -> BoxFuture<'static, ()> {
    Box::pin(async move {
        let mut attempt = 0;
        while !stop.is_aborted() {
            link.set(LinkStatus::Connecting, None);
            let outcome = session(&link, &stop).await.unwrap_or_else(|error| {
                if !stop.is_aborted() {
                    link.set(
                        LinkStatus::Offline,
                        Some(redact(&error.message).into_owned()),
                    );
                }
                Outcome::Failed
            });
            if matches!(outcome, Outcome::Refused) || stop.is_aborted() {
                return;
            }
            if matches!(outcome, Outcome::Closed) {
                attempt = 0;
            }
            lock(&link.state).status = LinkStatus::Offline;
            link.changed();
            let seconds = BACKOFF_SECONDS[attempt.min(BACKOFF_SECONDS.len() - 1)];
            if stop.sleep(Duration::from_secs(seconds)).await.is_err() {
                return;
            }
            attempt += 1;
        }
    })
}

async fn session(link: &Arc<LinkClient>, stop: &Abort) -> Result<Outcome> {
    let (saved, cookie) = {
        let state = lock(&link.state);
        (state.store.saved.clone(), state.store.cookie())
    };
    let (Some(saved), Some(cookie)) = (saved, cookie) else {
        return Ok(Outcome::Refused);
    };
    let cookie = format!("{REMOTE_COOKIE}={cookie}");
    let unreachable = |_| Error::internal("The server cannot be reached.");
    let probe = client()?
        .get(format!("{}/api/session", saved.url))
        .header("cookie", &cookie)
        .header("origin", &saved.url)
        .timeout(CONNECT)
        .send();
    let probe = tokio::select! {
        probe = probe => probe.map_err(unreachable)?,
        _ = stop.cancelled() => return Ok(Outcome::Failed),
    };
    if probe.status().as_u16() == 401 {
        link.set(
            LinkStatus::Refused,
            Some("The server removed this computer.".into()),
        );
        return Ok(Outcome::Refused);
    }
    if !probe.status().is_success() {
        let status = probe.status().as_u16();
        return Err(Error::internal(format!("The server answered {status}.")));
    }
    let address = format!("{}/api/link", saved.url.replacen("http", "ws", 1));
    let broken = |_| Error::internal("The server cannot be reached.");
    let mut request = address.into_client_request().map_err(broken)?;
    for (name, value) in [("cookie", &cookie), ("origin", &saved.url)] {
        let value = HeaderValue::from_str(value)
            .map_err(|_| Error::internal("The saved link is broken."))?;
        request.headers_mut().insert(name, value);
    }
    install_tls();
    let Ok(Ok((socket, _))) = timeout(CONNECT, connect_async(request)).await else {
        return Ok(Outcome::Failed);
    };
    let (mut sink, mut stream) = socket.split();
    let (send, mut queued) = mpsc::unbounded_channel::<String>();
    {
        let mut state = lock(&link.state);
        if stop.is_aborted() {
            return Ok(Outcome::Failed);
        }
        state.socket = Some(send);
    }
    link.send(&LinkFrame::Hello {
        computer_id: saved.device_id.clone(),
        name: fl_base::env::host_name(),
        version: link.options.version.clone(),
        shared: link.shared_projects(),
    });
    task::spawn("link refresh", refresh(Arc::clone(link)));

    // A computer that slept or changed networks keeps a dead socket that never closes by itself.
    let mut answered = true;
    let mut pings = interval_at(Instant::now() + PING, PING);
    loop {
        tokio::select! {
            _ = stop.cancelled() => {
                let frame = CloseFrame { code: CloseCode::Normal, reason: "disconnect".into() };
                let _ = timeout(CONNECT, sink.send(Message::Close(Some(frame)))).await;
                break;
            }
            text = queued.recv() => {
                let Some(text) = text else { break };
                if sink.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
            message = stream.next() => {
                let Some(Ok(message)) = message else { break };
                answered = true;
                match message {
                    Message::Text(text) => receive(link, &text),
                    Message::Binary(data) => receive(link, &String::from_utf8_lossy(&data)),
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            _ = pings.tick() => {
                if !answered {
                    break;
                }
                answered = false;
                link.send(&LinkFrame::Ping);
            }
        }
    }
    let (runtimes, forwards) = {
        let mut state = lock(&link.state);
        // A newer connection owns the socket; this one only ends itself.
        if !stop.is_aborted() {
            state.socket = None;
        }
        (
            std::mem::take(&mut state.runtimes),
            std::mem::take(&mut state.forwards),
        )
    };
    for (_, handlers) in runtimes.into_values() {
        handlers.exit(None, Some("link"));
    }
    for forward in forwards.into_values() {
        let _ = forward.send(Err("The server went offline.".into()));
    }
    Ok(Outcome::Closed)
}

#[derive(Deserialize)]
struct Named {
    name: String,
    version: String,
}

/// What the person sees of the server: its name and folders. Failing here leaves the link up.
fn refresh(link: Arc<LinkClient>) -> BoxFuture<'static, ()> {
    Box::pin(async move {
        if lock(&link.state).store.saved.is_none() {
            return;
        }
        let known = async {
            let command = JsonObject::from_iter([("type".to_owned(), "server.state".into())]);
            let named: Named = fl_base::json::from_value(link.forward(command, None).await?)
                .map_err(|_| Error::internal("The server sent no name."))?;
            let projects = link.list_projects().await?;
            let home = projects
                .iter()
                .find(|project| project.get("lines") == Some(&Value::Bool(true)))
                .and_then(|project| project.get("path")?.as_str())
                .map(str::to_owned);
            let written = {
                let mut state = lock(&link.state);
                let Some(mut saved) = state.store.saved.clone() else {
                    return Ok(false);
                };
                saved.server_name = Some(named.name);
                saved.server_version = Some(named.version);
                saved.server_home = home;
                state.store.save(saved, None)
            };
            written.await?;
            Ok::<_, Error>(true)
        };
        match known.await {
            Ok(true) => {
                link.set(LinkStatus::Online, None);
                (link.options.online)();
            }
            Ok(false) => {}
            Err(error) => link.set(
                LinkStatus::Online,
                Some(redact(&error.message).into_owned()),
            ),
        }
    })
}

/// The personal Atlas of the server is the space "server" here, never this computer's "personal".
fn at_server_space(mut message: JsonObject) -> JsonObject {
    if frames::string(&message, "type") == Some("atlas.changed")
        && frames::string(&message, "space") == Some("personal")
    {
        message.insert("space".into(), "server".into());
    }
    message
}

fn receive(link: &Arc<LinkClient>, raw: &str) {
    let Some(frame) = frames::read(raw) else {
        return;
    };
    match frame {
        LinkFrame::Ping => link.send(&LinkFrame::Pong),
        LinkFrame::Result {
            id,
            ok,
            value,
            error,
        } => {
            if let Some(forward) = lock(&link.state).forwards.remove(&id) {
                let _ = forward.send(if ok {
                    Ok(value.unwrap_or_default())
                } else {
                    Err(error.unwrap_or_else(|| "The server refused the command.".into()))
                });
            }
        }
        LinkFrame::Push { workspace, message } => {
            let handlers = lock(&link.state)
                .runtimes
                .get(&workspace)
                .map(|(_, handlers)| Arc::clone(handlers));
            if let Some(handlers) = handlers {
                handlers.line(&json::stringify(&Value::Object(at_server_space(message))));
            }
        }
        LinkFrame::Call {
            id,
            project,
            command,
        } => {
            let link = Arc::clone(link);
            task::spawn(
                "link call",
                Box::pin(async move {
                    let outcome = call(&link, &project, command)
                        .await
                        .map_err(|error| redact(&error.message).into_owned());
                    link.send(&frames::result(id, outcome));
                }),
            );
        }
        _ => {}
    }
}

/// One command of the server in a shared project; anything not on the list is refused.
async fn call(link: &Arc<LinkClient>, project: &str, command: JsonObject) -> Result<Value> {
    let kind = frames::string(&command, "type")
        .unwrap_or_default()
        .to_owned();
    if !LINK_CALLS.contains(&kind.as_str()) || !link.shares(project) {
        return Err(Error::invalid("Not allowed"));
    }
    let workspace = link.options.registry.open(json!({ "cwd": project }))?;
    let session = frames::string(&command, "sessionId").map(str::to_owned);
    if kind == "run"
        && let Some(session) = session.filter(|session| !session.is_empty())
    {
        lock(&link.state)
            .sessions
            .entry(project.to_owned())
            .or_default()
            .insert(session);
    }
    let limit = command_timeout(&kind, link.options.command_timeout);
    let command = CommandInput::parse(Value::Object(command))?;
    let reply = json::parse(&workspace.request(command, limit, None).await?)?;
    match frames::failure(&reply) {
        Some(error) => Err(Error::invalid(error.unwrap_or("Failed"))),
        None => Ok(reply),
    }
}
