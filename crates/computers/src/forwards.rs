//! Ports of other computers opened here. Only ever listens on loopback.

use std::collections::HashMap;
use std::sync::Arc;

use fl_base::{Abort, Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::connection::{Call, Connection};
use crate::pairing::PEER_TIMEOUT;
use crate::port_list::ListeningPort;
use crate::port_pipe::{Pipe, PipeLink, pipe};
use crate::socket::{Event, Outgoing, PeerSocket};

impl PipeLink for PeerSocket {
    fn text(&self, text: String) {
        self.send(Outgoing::Text(text));
    }

    fn binary(&self, data: Vec<u8>) {
        self.send(Outgoing::Binary(data));
    }

    fn close(&self) {
        PeerSocket::close(self, 1000);
    }
}

struct Forward {
    local: u16,
    stop: Abort,
    accepting: JoinHandle<()>,
}

#[derive(Default)]
pub(crate) struct Forwards(Mutex<HashMap<(String, u16), Forward>>);

/// One local connection into one WebSocket to the other computer. Fails at once while it is away.
async fn carry(connection: Arc<Connection>, port: u16, tcp: TcpStream, stop: Abort) {
    let Ok((socket, mut events)) = connection.socket(&format!("/api/computer/ports/{port}")) else {
        return;
    };
    let mut down = connection.down.subscribe();
    let opening = tokio::time::sleep(PEER_TIMEOUT);
    tokio::pin!(opening);
    let mut waiting = Some(tcp);
    let mut link: Option<Pipe> = None;
    loop {
        tokio::select! {
            event = events.recv() => match event {
                None => break,
                Some(Event::Open) => {
                    link = waiting
                        .take()
                        .map(|tcp| pipe(tcp, Arc::new(socket.clone())));
                }
                Some(Event::Text(text)) => {
                    if let Some(link) = &link {
                        link.message_text(&text);
                    }
                }
                Some(Event::Binary(data)) => {
                    if let Some(link) = &link {
                        link.message_binary(&data);
                    }
                }
            },
            () = &mut opening, if link.is_none() => break,
            _ = down.changed() => break,
            _ = stop.cancelled() => break,
        }
    }
    socket.terminate();
    if let Some(link) = link {
        if stop.is_aborted() {
            return;
        }
        link.closed();
    }
}

#[derive(Deserialize)]
struct Listed {
    ports: Vec<ListeningPort>,
}

async fn remote_ports(connection: &Connection) -> Result<Vec<ListeningPort>> {
    let reply = connection.call(Call::get("/api/computer/ports")).await?;
    if !reply.ok() {
        return Err(Error::internal(format!(
            "The computer answered {}.",
            reply.status()
        )));
    }
    let listed: Listed = fl_base::json::from_value(reply.json().await?)?;
    if listed.ports.len() > 500 || listed.ports.iter().any(|entry| entry.port == 0) {
        return Err(Error::invalid("The computer listed no ports."));
    }
    Ok(listed.ports)
}

impl Forwards {
    /// The list of the other computer, with `local` on the ports that are open here.
    pub(crate) async fn list(&self, connection: &Connection) -> Result<Vec<Value>> {
        let mine: Vec<(u16, u16)> = self
            .0
            .lock()
            .await
            .iter()
            .filter(|((computer, _), _)| *computer == connection.id)
            .map(|((_, port), forward)| (*port, forward.local))
            .collect();
        let ports = match remote_ports(connection).await {
            Ok(ports) => ports,
            // Open forwards stay listed while the computer is away.
            Err(error) if mine.is_empty() => return Err(error),
            Err(_) => Vec::new(),
        };
        let mut found = std::collections::BTreeMap::new();
        for entry in ports {
            found.insert(entry.port, json!(entry));
        }
        for (port, local) in mine {
            let entry = found
                .entry(port)
                .or_insert_with(|| json!({ "port": port, "program": null, "cwd": null }));
            entry["local"] = local.into();
        }
        Ok(found.into_values().collect())
    }

    pub(crate) async fn open(&self, connection: &Arc<Connection>, port: u16) -> Result<u16> {
        let mut open = self.0.lock().await;
        let key = (connection.id.clone(), port);
        if let Some(forward) = open.get(&key) {
            return Ok(forward.local);
        }
        // The same number when this computer has it free, so that links in the page keep working.
        let listener = match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => listener,
            Err(_) => TcpListener::bind(("127.0.0.1", 0)).await?,
        };
        let local = listener.local_addr()?.port();
        let stop = Abort::new();
        let (connection, stopped) = (Arc::clone(connection), stop.clone());
        let accepting = fl_base::task::spawn(
            "port forward",
            Box::pin(async move {
                loop {
                    let accepted = tokio::select! {
                        accepted = listener.accept() => accepted,
                        _ = stopped.cancelled() => break,
                    };
                    let Ok((tcp, _)) = accepted else {
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        continue;
                    };
                    let work = carry(Arc::clone(&connection), port, tcp, stopped.clone());
                    fl_base::task::spawn("forwarded connection", Box::pin(work));
                }
            }),
        );
        open.insert(
            key,
            Forward {
                local,
                stop,
                accepting,
            },
        );
        Ok(local)
    }

    /// Closes one forwarded port of a computer, or all of them.
    pub(crate) async fn close(&self, computer: &str, port: Option<u16>) {
        let mut open = self.0.lock().await;
        let gone: Vec<(String, u16)> = open
            .keys()
            .filter(|(id, known)| id == computer && port.is_none_or(|port| port == *known))
            .cloned()
            .collect();
        for key in gone {
            if let Some(forward) = open.remove(&key) {
                forward.stop.cancel();
                let _ = forward.accepting.await;
            }
        }
    }

    pub(crate) async fn stop(&self) {
        let all: Vec<Forward> = self
            .0
            .lock()
            .await
            .drain()
            .map(|(_, forward)| forward)
            .collect();
        for forward in all {
            forward.stop.cancel();
            let _ = forward.accepting.await;
        }
    }
}
